//! Recording, media import, library/editor, enhancement and export commands.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State};

use crate::error::{AppError, AppResult};
use crate::events::{self, emit};
use crate::media::ffmpeg::{self, FfmpegStatus};
use crate::media::jobs::{JobInfo, NewJob};
use crate::paths::atomic_write;
use crate::recording::{self, RecordingStatus};
use crate::security::{self, SecretProvider};
use crate::state::AppState;
use crate::storage::learned::{self, Learned};
use crate::storage::recordings::{self, Recording};
use crate::storage::transcripts::{self, ListFilter, TranscriptDetail, TranscriptSummary};
use crate::storage::usage;
use crate::transcription::enhancement::{self, Enhanced, Preset};
use crate::transcription::local::SpeechDir;
use crate::transcription::registry;
use crate::transcription::smart::{self, Style, TextModel};

pub const AUDIO_EXTS: &[&str] = &["wav", "mp3", "m4a", "aac", "flac", "ogg", "opus", "wma", "webm"];
pub const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v"];
const MAX_IMPORT_BYTES: u64 = 8 * 1024 * 1024 * 1024;

// ---------- recording ----------

#[tauri::command]
pub async fn recording_status(state: State<'_, AppState>) -> AppResult<RecordingStatus> {
    Ok(recording::status(&state))
}

#[tauri::command]
pub async fn start_recording(app: AppHandle, title: Option<String>) -> AppResult<RecordingStatus> {
    tauri::async_runtime::spawn_blocking(move || recording::start(&app, title))
        .await
        .map_err(|_| AppError::Internal("recording start crashed".into()))?
}

#[tauri::command]
pub async fn pause_recording(app: AppHandle, paused: bool) -> AppResult<RecordingStatus> {
    recording::set_paused(&app, paused)
}

#[tauri::command]
pub async fn stop_recording(app: AppHandle) -> AppResult<Option<Recording>> {
    tauri::async_runtime::spawn_blocking(move || recording::stop(&app))
        .await
        .map_err(|_| AppError::Internal("recording stop crashed".into()))?
}

#[tauri::command]
pub async fn discard_recording(app: AppHandle) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || recording::discard(&app))
        .await
        .map_err(|_| AppError::Internal("recording discard crashed".into()))?
}

#[tauri::command]
pub async fn list_recordings(
    state: State<'_, AppState>,
    query: Option<String>,
    favorites_only: Option<bool>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> AppResult<Vec<Recording>> {
    recordings::list(
        &state.db,
        query.as_deref().unwrap_or(""),
        favorites_only.unwrap_or(false),
        limit.unwrap_or(100),
        offset.unwrap_or(0),
    )
}

#[tauri::command]
pub async fn rename_recording(app: AppHandle, state: State<'_, AppState>, id: String, title: String) -> AppResult<()> {
    recordings::rename(&state.db, &id, &title)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn favorite_recording(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    favorite: bool,
) -> AppResult<()> {
    recordings::set_favorite(&state.db, &id, favorite)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn delete_recording(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    let path = recordings::delete(&state.db, &id)?;
    if let Err(e) = std::fs::remove_file(&path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!("could not delete recording file: {e}");
        }
    }
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn open_recording_external(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    reveal: bool,
) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let r = recordings::get(&state.db, &id)?;
    if !Path::new(&r.file_path).is_file() {
        return Err(AppError::NotFound("The recording file is missing on disk.".into()));
    }
    if !reveal && crate::system::open_unelevated(&r.file_path) {
        return Ok(());
    }
    let res = if reveal {
        app.opener().reveal_item_in_dir(&r.file_path)
    } else {
        app.opener().open_path(&r.file_path, None::<&str>)
    };
    res.map_err(|e| AppError::Io(format!("could not open the file: {e}")))
}

/// Saves a copy of a recording as WAV, MP3, M4A or FLAC. The recording itself is not changed.
#[tauri::command]
pub async fn export_recording(state: State<'_, AppState>, id: String, path: String) -> AppResult<()> {
    let r = recordings::get(&state.db, &id)?;
    let source = PathBuf::from(&r.file_path);
    if !source.is_file() {
        return Err(AppError::NotFound("The recording file is missing on disk.".into()));
    }
    // Android: the save window gives a link; the copy is the WAV itself (no FFmpeg on a phone).
    if cfg!(target_os = "android") && path.starts_with("content://") {
        let (s, l) = (source.to_string_lossy().to_string(), path.clone());
        let ok = tauri::async_runtime::spawn_blocking(move || crate::phone::imp::write_uri(&s, &l))
            .await
            .map_err(|_| AppError::Internal("copying the recording crashed".into()))?;
        return if ok {
            Ok(())
        } else {
            Err(AppError::Io("The copy could not be saved there. Choose another place.".into()))
        };
    }
    let target = PathBuf::from(&path);
    let format = target.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !target.is_absolute() || !ffmpeg::EXPORT_FORMATS.contains(&format.as_str()) {
        return Err(AppError::Validation("Choose a full path that ends with .mp3, .m4a, .flac or .wav.".into()));
    }
    if std::fs::canonicalize(&target).is_ok_and(|t| std::fs::canonicalize(&source).is_ok_and(|s| s == t)) {
        return Err(AppError::Validation("This is the recording itself. Choose another name or folder.".into()));
    }
    // Written beside the target and renamed at the end, so that no half file stays behind.
    let part = target.with_extension(format!("part.{format}"));
    let done = if format == "wav" {
        let (from, to) = (source.clone(), part.clone());
        tauri::async_runtime::spawn_blocking(move || std::fs::copy(from, to).map(|_| ()).map_err(AppError::from))
            .await
            .map_err(|_| AppError::Internal("copying the recording crashed".into()))?
    } else {
        let s = state.settings();
        match ffmpeg::locate(s.media.ffmpeg_dir.as_deref()) {
            Some((tools, _)) => ffmpeg::convert(&tools, &source, &part, &format, s.performance.ffmpeg_threads).await,
            None => Err(AppError::Validation(
                "FFmpeg is needed for MP3, M4A and FLAC. Install it and choose its folder in Settings > Media, or save \
                 the recording as WAV."
                    .into(),
            )),
        }
    };
    let done = done.and_then(|()| std::fs::rename(&part, &target).map_err(AppError::from));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

fn file_provider(state: &AppState) -> AppResult<(String, String)> {
    let s = state.settings();
    let provider = s.ai.file_provider.clone();
    if provider.is_empty() {
        return Err(AppError::Validation(
            "Choose how to transcribe files under AI Providers first: the local engine (no key) or a cloud provider."
                .into(),
        ));
    }
    let model = s.ai.model_for(&provider, "file").to_string();
    if provider == "local" {
        if !SpeechDir(state.paths.speech_dir.clone()).ready(&model) {
            return Err(AppError::Validation(
                "Download a local speech model under AI Providers > Local models first.".into(),
            ));
        }
        return Ok((provider, model));
    }
    if model.is_empty() {
        return Err(AppError::Validation("Choose a file transcription model under AI Providers.".into()));
    }
    security::require_key(SecretProvider::parse(&provider)?)?;
    Ok((provider, model))
}

#[tauri::command]
pub async fn transcribe_recording(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<JobInfo> {
    let r = recordings::get(&state.db, &id)?;
    let (provider, model) = file_provider(&state)?;
    state.jobs.enqueue(
        &app,
        NewJob {
            source: Path::new(&r.file_path),
            title: r.title.clone(),
            source_type: "recording",
            source_id: Some(r.id.clone()),
            provider,
            model,
        },
    )
}

/// Removes the `\\?\` verbatim prefix that `canonicalize` adds, keeping UNC paths valid.
pub fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    }
}

/// Checks one import candidate and returns its cleaned path and title.
/// Android gives content:// links, not paths: each is copied into the app's cache first. Elsewhere unchanged.
fn on_phone(paths: Vec<String>) -> AppResult<Vec<String>> {
    if !cfg!(target_os = "android") {
        return Ok(paths);
    }
    paths
        .into_iter()
        .map(|p| {
            if !p.starts_with("content://") {
                return Ok(p);
            }
            crate::phone::imp::import_uri(&p).ok_or_else(|| {
                AppError::Validation("This file could not be read. Choose it again or pick another.".into())
            })
        })
        .collect()
}

/// Android: writes `bytes` into the document chosen in the save window (a content:// link).
fn save_to_link(temp_dir: &std::path::Path, name: &str, bytes: &[u8], link: &str) -> AppResult<()> {
    std::fs::create_dir_all(temp_dir)?;
    let temp = temp_dir.join(name);
    std::fs::write(&temp, bytes)?;
    let ok = crate::phone::imp::write_uri(&temp.to_string_lossy(), link);
    let _ = std::fs::remove_file(&temp);
    if ok {
        Ok(())
    } else {
        Err(AppError::Io("The file could not be saved there. Choose another place.".into()))
    }
}

fn validate_import(p: &str) -> AppResult<(PathBuf, String)> {
    let path = std::fs::canonicalize(p).map_err(|_| AppError::Validation(format!("File not found: {p}")))?;
    let meta = std::fs::metadata(&path)?;
    if !meta.is_file() {
        return Err(AppError::Validation(format!("Not a file: {p}")));
    }
    if meta.len() == 0 {
        return Err(AppError::Validation(format!("The file is empty: {p}")));
    }
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(AppError::Validation(format!("The file is larger than 8 GB: {p}")));
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if !AUDIO_EXTS.contains(&ext.as_str()) && !VIDEO_EXTS.contains(&ext.as_str()) {
        return Err(AppError::Validation(format!("Unsupported file type '.{ext}': {p}")));
    }
    let title = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported file").to_string();
    Ok((PathBuf::from(strip_verbatim(&path.to_string_lossy())), title))
}

// ---------- media import ----------

#[tauri::command]
pub async fn ffmpeg_status(state: State<'_, AppState>) -> AppResult<FfmpegStatus> {
    Ok(ffmpeg::status(state.settings().media.ffmpeg_dir.as_deref()).await)
}

#[tauri::command]
pub async fn import_files(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> AppResult<Vec<JobInfo>> {
    if paths.is_empty() || paths.len() > 50 {
        return Err(AppError::Validation("Select between 1 and 50 files.".into()));
    }
    let (provider, model) = file_provider(&state)?;
    // Validate every file first, so one bad file does not leave half of a selection queued.
    let paths = on_phone(paths)?;
    let checked = paths.iter().map(|p| validate_import(p)).collect::<AppResult<Vec<_>>>()?;
    let mut jobs = Vec::new();
    for (clean, title) in checked {
        jobs.push(state.jobs.enqueue(
            &app,
            NewJob {
                source: &clean,
                title,
                source_type: "file",
                source_id: None,
                provider: provider.clone(),
                model: model.clone(),
            },
        )?);
    }
    Ok(jobs)
}

#[tauri::command]
pub async fn list_jobs(state: State<'_, AppState>) -> AppResult<Vec<JobInfo>> {
    Ok(state.jobs.list())
}

#[tauri::command]
pub async fn cancel_job(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.jobs.cancel(&app, &id);
    Ok(())
}

#[tauri::command]
pub async fn retry_job(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    let (provider, model) = file_provider(&state)?;
    state.jobs.retry(&app, &id, provider, model)
}

#[tauri::command]
pub async fn clear_finished_jobs(state: State<'_, AppState>) -> AppResult<()> {
    state.jobs.clear_finished();
    Ok(())
}

// ---------- library / editor ----------

#[tauri::command]
pub async fn list_transcripts(state: State<'_, AppState>, filter: ListFilter) -> AppResult<Vec<TranscriptSummary>> {
    transcripts::list(&state.db, &filter)
}

#[tauri::command]
pub async fn get_transcript(state: State<'_, AppState>, id: String) -> AppResult<TranscriptDetail> {
    transcripts::get(&state.db, &id)
}

#[tauri::command]
pub async fn update_transcript_text(
    state: State<'_, AppState>,
    id: String,
    version: String,
    text: String,
) -> AppResult<()> {
    if let Some(language) = version.strip_prefix("translation:") {
        return transcripts::update_translation(&state.db, &id, language, &text);
    }
    transcripts::update_text(&state.db, &id, &version, &text)
}

/// Learns from a finished edit. Separate from saving, which happens by itself while somebody is still typing: half a word
/// is not a correction. Returns how many misheard words were learned.
#[tauri::command]
pub async fn learn_from_edit(state: State<'_, AppState>, before: String, after: String) -> AppResult<usize> {
    if !state.settings().voice.learn || before == after {
        return Ok(0);
    }
    learned::from_edit(&state.db, &before, &after)
}

/// The audio file a transcript was made from, if it is still there.
fn audio_of(state: &AppState, t: &TranscriptDetail) -> Option<PathBuf> {
    let recording = t.source_id.as_deref().filter(|_| t.source_type == "recording");
    let path = match recording.and_then(|id| recordings::get(&state.db, id).ok()) {
        Some(r) => r.file_path,
        None => t.source_path.clone()?,
    };
    let path = PathBuf::from(path);
    path.is_file().then_some(path)
}

/// Lets the window play the file a transcript was made from, and only this file. None when it is gone.
#[tauri::command]
pub async fn transcript_audio(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<Option<String>> {
    let Some(path) = audio_of(&state, &transcripts::get(&state.db, &id)?) else { return Ok(None) };
    app.asset_protocol_scope()
        .allow_file(&path)
        .map_err(|e| AppError::Io(format!("the file cannot be played: {e}")))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Transcribes the source of a transcript again with the provider chosen now. The old transcript stays.
#[tauri::command]
pub async fn transcribe_again(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<JobInfo> {
    let t = transcripts::get(&state.db, &id)?;
    let path = audio_of(&state, &t)
        .ok_or_else(|| AppError::NotFound("The audio file of this transcript is not there any more.".into()))?;
    let (provider, model) = file_provider(&state)?;
    let from_recording = t.source_type == "recording";
    state.jobs.enqueue(
        &app,
        NewJob {
            source: &path,
            title: t.title,
            source_type: if from_recording { "recording" } else { "file" },
            source_id: t.source_id.filter(|_| from_recording),
            provider,
            model,
        },
    )
}

/// The providers that transcripts were made with, for the filter of the library.
#[tauri::command]
pub async fn transcript_providers(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    transcripts::providers(&state.db)
}

#[tauri::command]
pub async fn get_learned(state: State<'_, AppState>) -> AppResult<Learned> {
    learned::load(&state.db)
}

/// Adds a correction by hand, or changes whether one is always applied.
#[tauri::command]
pub async fn set_correction(
    state: State<'_, AppState>,
    heard: String,
    meant: String,
    always: bool,
) -> AppResult<Learned> {
    if heard.trim().is_empty() || meant.trim().is_empty() || heard.trim() == meant.trim() {
        return Err(AppError::Validation("Enter the word as it is heard and the word you mean.".into()));
    }
    learned::change(&state.db, |l| match l.corrections.iter_mut().find(|c| c.heard == heard && c.meant == meant) {
        Some(c) => c.always = always,
        None => l.add_correction(&heard, &meant, 1, always),
    })
}

/// `kind`: "correction" (value = the heard words, `meant` the other), "name" or "language".
#[tauri::command]
pub async fn forget_learned(
    state: State<'_, AppState>,
    kind: String,
    value: String,
    meant: Option<String>,
) -> AppResult<Learned> {
    learned::change(&state.db, |l| match kind.as_str() {
        "correction" => l.corrections.retain(|c| !(c.heard == value && Some(&c.meant) == meant.as_ref())),
        "name" => l.names.iter_mut().filter(|n| n.value == value).for_each(|n| n.hidden = true),
        _ => l.languages.iter_mut().filter(|n| n.value == value).for_each(|n| n.hidden = true),
    })
}

#[tauri::command]
pub async fn clear_learned(state: State<'_, AppState>) -> AppResult<Learned> {
    learned::change(&state.db, |l| *l = Learned::default())
}

#[tauri::command]
pub async fn rename_transcript(app: AppHandle, state: State<'_, AppState>, id: String, title: String) -> AppResult<()> {
    transcripts::rename(&state.db, &id, &title)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn favorite_transcript(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    favorite: bool,
) -> AppResult<()> {
    transcripts::set_favorite(&state.db, &id, favorite)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn set_transcript_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    folder: Option<String>,
) -> AppResult<()> {
    transcripts::set_folder(&state.db, &id, folder.as_deref())?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn list_folders(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    transcripts::folders(&state.db)
}

#[tauri::command]
pub async fn delete_transcript(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    transcripts::delete(&state.db, &id)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn clear_history(app: AppHandle, state: State<'_, AppState>) -> AppResult<usize> {
    let n = transcripts::delete_all(&state.db)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(n)
}

/// Statistics of the last "hour", of "today", or of the last days ("7"; "0" = everything).
#[tauri::command]
pub async fn usage_summary(state: State<'_, AppState>, period: String) -> AppResult<usage::Summary> {
    usage::summary(&state.db, usage::Period::parse(&period))
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TranslationProgress {
    id: String,
    done: usize,
    total: usize,
}

/// Writes the original words of a transcript in English letters, without a provider: Hindi, Bengali, Odia and other
/// Indian scripts. Returns false when another script needs the AI (`translate_transcript` with "latin").
#[tauri::command]
pub async fn english_letters(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<bool> {
    let t = transcripts::get(&state.db, &id)?;
    // "Speaker 1: main ghar …" begins a sentence after the name as well.
    let line = |line: &str| match line.split_once(": ").filter(|(name, _)| name.chars().count() <= 40) {
        Some((name, said)) => format!("{}: {}", crate::romanise::romanise(name), crate::romanise::romanise(said)),
        None => crate::romanise::romanise(line),
    };
    let text = t.original_text.split('\n').map(line).collect::<Vec<_>>().join("\n");
    if text.trim().is_empty() {
        return Err(AppError::Validation("This transcript is empty.".into()));
    }
    if crate::language::latin_share(&text) < 0.95 {
        return Ok(false);
    }
    transcripts::save_translation(&state.db, &id, transcripts::LATIN, &t.original_text, &text)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(true)
}

/// Translates a saved transcript, in the version that is selected, and keeps the result next to it. Speaker names stay.
/// "latin" is no language: the original words stay, in English letters. Returns how many parts could not be translated.
#[tauri::command]
pub async fn translate_transcript(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    language: String,
) -> AppResult<usize> {
    let s = state.settings();
    if !s.ai.enhancement_enabled {
        return Err(AppError::Validation("AI enhancement is turned off in Settings. Turn it on to translate.".into()));
    }
    let letters = language == transcripts::LATIN;
    if !letters && crate::language::target(&language).is_none() {
        return Err(AppError::Validation("Choose a language to translate into.".into()));
    }
    let provider = s.ai.enhance_provider.clone();
    if !registry::supports(&provider, "text") {
        return Err(AppError::Validation("Choose a provider for AI enhancement under AI Providers first.".into()));
    }
    let t = transcripts::get(&state.db, &id)?;
    let source = if letters { t.original_text.clone() } else { t.selected_text().to_string() };
    if source.trim().is_empty() {
        return Err(AppError::Validation("This transcript is empty.".into()));
    }
    let key = security::require_key(SecretProvider::parse(&provider)?)?;
    let model = s.ai.model_for(&provider, "text");
    let model = TextModel::new(&provider, &key, model, s.ai.place(&provider)).ok_or_else(|| {
        AppError::Validation("Choose a text model for this provider under AI Providers first.".into())
    })?;
    let words = learned::load(&state.db)?;
    let style = if letters {
        Style::new(None, "", "latin", words, &t.languages, &s.voice.vocabulary)
    } else {
        Style::new(Some("full"), &language, "native", words, &t.languages, &s.voice.vocabulary)
    };
    let progress = |done: usize, total: usize| {
        emit(&app, events::TRANSLATION_PROGRESS, TranslationProgress { id: id.clone(), done, total });
    };
    let (text, kept) = smart::rewrite(&model, &style, &source, progress).await?;
    if text.trim() == source.trim() {
        return Err(AppError::Validation(if letters {
            "The AI returned no text in English letters. Try again.".into()
        } else {
            "The AI returned no translation. The transcript may already be in that language; otherwise try again."
                .into()
        }));
    }
    transcripts::save_translation(&state.db, &id, &language, &source, &text)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(kept)
}

#[tauri::command]
pub async fn delete_translation(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    language: String,
) -> AppResult<()> {
    transcripts::delete_translation(&state.db, &id, &language)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

/// The newest transcript made from each recording: recording id and transcript id.
#[tauri::command]
pub async fn recording_transcripts(state: State<'_, AppState>) -> AppResult<std::collections::HashMap<String, String>> {
    transcripts::of_recordings(&state.db)
}

#[tauri::command]
pub async fn clear_usage(state: State<'_, AppState>) -> AppResult<()> {
    usage::clear(&state.db)
}

/// "Speaker 1" becomes a name in the whole transcript, in both versions.
#[tauri::command]
pub async fn rename_speaker(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    from: String,
    to: String,
) -> AppResult<()> {
    transcripts::rename_speaker(&state.db, &id, &from, &to)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn select_text_version(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    version: String,
) -> AppResult<()> {
    transcripts::select_version(&state.db, &id, &version)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub async fn accept_enhanced(app: AppHandle, state: State<'_, AppState>, id: String, text: String) -> AppResult<()> {
    transcripts::accept_enhanced(&state.db, &id, &text)?;
    emit(&app, events::LIBRARY_CHANGED, ());
    Ok(())
}

/// Returns a preview only. Nothing is saved until the user accepts.
#[tauri::command]
pub async fn enhance_text(
    state: State<'_, AppState>,
    text: String,
    preset: Preset,
    custom: Option<String>,
    provider: Option<String>,
) -> AppResult<Enhanced> {
    let s = state.settings();
    if !s.ai.enhancement_enabled {
        return Err(AppError::Validation("AI enhancement is turned off in Settings.".into()));
    }
    let provider = provider.filter(|p| !p.is_empty()).unwrap_or(s.ai.enhance_provider.clone());
    if !registry::supports(&provider, "text") {
        return Err(AppError::Validation("Choose an enhancement provider under AI Providers first.".into()));
    }
    let model = s.ai.model_for(&provider, "text").to_string();
    let key = security::require_key(SecretProvider::parse(&provider)?)?;
    let mut system = enhancement::instructions(preset, custom.as_deref())?;
    system.push_str(&learned::load(&state.db)?.hints(&s.voice.vocabulary));
    Ok(enhancement::enhance(&provider, &key, &model, &system, &text, s.ai.place(&provider), preset).await?)
}

#[tauri::command]
pub async fn export_transcript(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    format: String,
    path: String,
    language: Option<String>,
) -> AppResult<()> {
    let mut t = transcripts::get(&state.db, &id)?;
    if let Some(language) = language {
        t = crate::media::export::translated(t, &language)?;
    }
    let body = crate::media::export::render(&t, &format)?;
    if cfg!(target_os = "android") && path.starts_with("content://") {
        use tauri::Manager;
        let dir = app.path().app_cache_dir().map_err(|e| AppError::Io(e.to_string()))?.join("exports");
        return save_to_link(&dir, &format!("export.{format}"), body.as_bytes(), &path);
    }
    let target = PathBuf::from(&path);
    if !target.is_absolute() {
        return Err(AppError::Validation("Choose a full output path.".into()));
    }
    let ext = target.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext != format {
        return Err(AppError::Validation(format!("The file name must end with .{format}")));
    }
    let bytes = if format == "txt" || format == "md" {
        // UTF-8 BOM helps Windows Notepad versions detect the encoding.
        let mut b = vec![0xEF, 0xBB, 0xBF];
        b.extend_from_slice(body.replace('\n', "\r\n").as_bytes());
        b
    } else {
        body.into_bytes()
    };
    atomic_write(&target, &bytes)
}

#[cfg(test)]
mod tests {
    use super::strip_verbatim;

    #[test]
    fn strips_verbatim_prefix_and_keeps_unc_valid() {
        assert_eq!(strip_verbatim(r"\\?\C:\media\a.mp3"), r"C:\media\a.mp3");
        assert_eq!(strip_verbatim(r"\\?\UNC\server\share\a.mp3"), r"\\server\share\a.mp3");
        assert_eq!(strip_verbatim(r"C:\plain.wav"), r"C:\plain.wav");
    }
}
