//! Bounded transcription job queue for imported media and recordings.
//! Pipeline: validate -> normalise to mono 16 kHz WAV (native for WAV, FFmpeg otherwise) ->
//! chunk below provider limits at quiet points -> transcribe chunk by chunk (retries for
//! transient errors) -> join in order -> save. Progress is reported by completed chunks.
//! A failed job keeps its finished chunks so "Retry" resumes instead of starting over, with the provider chosen by then.
//! Gemini's limits count per model: when one is used up, the next Gemini model goes on and the job says so.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tokio::sync::{mpsc, Semaphore};
use tokio_util::sync::CancellationToken;

use super::ffmpeg;
use crate::audio::wav::{self, WavChunk};
use crate::error::{AppError, AppResult};
use crate::events::{self, emit};
use crate::insertion::join_piece;
use crate::security::{self, SecretProvider};
use crate::state::AppState;
use crate::storage::learned;
use crate::storage::settings::AppSettings;
use crate::storage::transcripts::{self, NewSegment, NewTranscript};
use crate::storage::{job_speed, usage, Db};
use crate::transcription::health::Health;
use crate::transcription::http::with_retries;
use crate::transcription::local::{self, SpeechDir};
use crate::transcription::smart::{self, Style, TextModel};
use crate::transcription::speakers::{self, Known};
use crate::transcription::types::{FileTranscription, ProviderError, ProviderErrorKind, TranscriptionOptions};
use crate::transcription::{compat, gemini, hosted, openai, qwen};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub id: String,
    pub title: String,
    pub source_path: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub provider: String,
    pub model: String,
    /// queued | preparing | transcribing | completed | failed | cancelled
    pub status: String,
    pub stage: String,
    /// Something to know while it goes on, for example that another model took over.
    pub note: Option<String>,
    pub chunks_done: usize,
    pub chunks_total: usize,
    pub error: Option<String>,
    pub transcript_id: Option<String>,
    pub duration_ms: Option<i64>,
    /// Unix time in ms when the current part started.
    pub part_started_at: Option<i64>,
    /// Expected ms from then until all parts are done, from how long this model took before.
    pub expected_ms: Option<i64>,
}

/// What to transcribe and with which provider/model.
pub struct NewJob<'a> {
    pub source: &'a Path,
    pub title: String,
    /// "recording" | "file"
    pub source_type: &'a str,
    pub source_id: Option<String>,
    pub provider: String,
    pub model: String,
}

struct JobEntry {
    info: JobInfo,
    cancel: CancellationToken,
    chunks: Vec<WavChunk>,
    results: Vec<FileTranscription>,
    /// The voices heard in the finished parts.
    known: Known,
    /// The models that did the finished parts.
    models: Vec<String>,
    temp_dir: PathBuf,
}

/// The job semaphore holds two permits. With a limit of 1 a job takes both, so it runs alone; with a
/// limit of 2 a job takes one. A job started under the old limit keeps its permits, so after a
/// change from 2 to 1 the next job waits until the running ones finish.
const JOB_PERMITS: u32 = 2;

fn permits_per_job(limit: usize) -> u32 {
    if limit >= 2 {
        1
    } else {
        JOB_PERMITS
    }
}

/// Jobs allowed at once right now: the setting (1 or 2), but always 1 in low-resource mode.
fn job_limit(setting: u8, low_resource: bool) -> usize {
    if low_resource {
        1
    } else {
        setting.clamp(1, 2) as usize
    }
}

fn current_job_limit(app: &AppHandle) -> usize {
    let state = app.state::<AppState>();
    let setting = state.settings.read().map(|s| s.performance.max_concurrent_jobs).unwrap_or(1);
    job_limit(setting, state.is_low_resource())
}

pub struct JobManager {
    jobs: Mutex<HashMap<String, JobEntry>>,
    order: Mutex<Vec<String>>,
    tx: OnceLock<mpsc::UnboundedSender<String>>,
}

impl JobManager {
    pub fn new() -> Self {
        JobManager { jobs: Mutex::new(HashMap::new()), order: Mutex::new(Vec::new()), tx: OnceLock::new() }
    }

    /// Starts the worker loop. The number of jobs that may run at once (1 or 2) is read from the
    /// current settings each time a job is about to start, so a change applies without a restart.
    pub fn start_worker(&self, app: AppHandle) {
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        if self.tx.set(tx).is_err() {
            return;
        }
        let sem = Arc::new(Semaphore::new(JOB_PERMITS as usize));
        tauri::async_runtime::spawn(async move {
            while let Some(id) = rx.recv().await {
                // The setting may change while this job waits for a slot: check again once it has one.
                let permit = loop {
                    let wanted = permits_per_job(current_job_limit(&app));
                    let Ok(permit) = sem.clone().acquire_many_owned(wanted).await else { return };
                    if permits_per_job(current_job_limit(&app)) == wanted {
                        break permit;
                    }
                };
                let app2 = app.clone();
                tauri::async_runtime::spawn(async move {
                    run_job(&app2, &id).await;
                    drop(permit);
                });
            }
        });
    }

    pub fn list(&self) -> Vec<JobInfo> {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let order = self.order.lock().unwrap_or_else(|e| e.into_inner());
        order.iter().rev().filter_map(|id| jobs.get(id).map(|j| j.info.clone())).collect()
    }

    fn update(&self, app: &AppHandle, id: &str, f: impl FnOnce(&mut JobInfo)) {
        let info = {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            match jobs.get_mut(id) {
                Some(j) => {
                    f(&mut j.info);
                    j.info.clone()
                }
                None => return,
            }
        };
        emit(app, events::JOB_PROGRESS, info);
    }

    pub fn enqueue(&self, app: &AppHandle, job: NewJob<'_>) -> AppResult<JobInfo> {
        let NewJob { source, title, source_type, source_id, provider, model } = job;
        let id = crate::storage::db::new_id();
        let state = app.state::<AppState>();
        let info = JobInfo {
            id: id.clone(),
            title,
            source_path: source.to_string_lossy().into(),
            source_type: source_type.into(),
            source_id,
            provider,
            model,
            status: "queued".into(),
            stage: "Waiting in queue".into(),
            note: None,
            chunks_done: 0,
            chunks_total: 0,
            error: None,
            transcript_id: None,
            duration_ms: None,
            part_started_at: None,
            expected_ms: None,
        };
        let entry = JobEntry {
            info: info.clone(),
            cancel: CancellationToken::new(),
            chunks: Vec::new(),
            results: Vec::new(),
            known: Known::default(),
            models: Vec::new(),
            temp_dir: state.paths.temp_jobs_dir.join(&id),
        };
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), entry);
        self.order.lock().unwrap_or_else(|e| e.into_inner()).push(id.clone());
        self.tx.get().ok_or_else(|| AppError::Internal("job queue not running".into()))?.send(id).ok();
        emit(app, events::JOB_PROGRESS, info.clone());
        Ok(info)
    }

    pub fn cancel(&self, app: &AppHandle, id: &str) {
        let was_queued = {
            let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            match jobs.get(id) {
                Some(j) => {
                    j.cancel.cancel();
                    j.info.status == "queued" || j.info.status == "failed"
                }
                None => false,
            }
        };
        if was_queued {
            self.cleanup_temp(id);
            self.update(app, id, |i| {
                i.status = "cancelled".into();
                i.stage = "Cancelled".into();
            });
        }
    }

    /// Goes on with the provider and model that are chosen now. Finished parts stay, unless the new provider needs
    /// shorter ones.
    pub fn retry(&self, app: &AppHandle, id: &str, provider: String, model: String) -> AppResult<()> {
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let j = jobs.get_mut(id).ok_or_else(|| AppError::NotFound("Job not found".into()))?;
            if j.info.status != "failed" {
                return Err(AppError::Validation("Only failed jobs can be retried.".into()));
            }
            if j.info.provider != provider {
                let longest = j.chunks.iter().map(|c| c.end_ms - c.start_ms).max().unwrap_or(0);
                if provider != "local" && longest > i64::from(chunk_secs(&provider)) * 1000 {
                    let _ = std::fs::remove_dir_all(&j.temp_dir);
                    j.chunks.clear();
                    j.results.clear();
                    j.models.clear();
                    j.known = Known::default();
                    j.info.chunks_done = 0;
                }
            }
            j.info.provider = provider;
            j.info.model = model;
            j.info.note = None;
            j.cancel = CancellationToken::new();
            j.info.status = "queued".into();
            j.info.stage = "Waiting in queue (resuming)".into();
            j.info.error = None;
        }
        self.tx.get().ok_or_else(|| AppError::Internal("job queue not running".into()))?.send(id.to_string()).ok();
        self.update(app, id, |_| {});
        Ok(())
    }

    /// Removes finished (completed/failed/cancelled) jobs from the list.
    pub fn clear_finished(&self) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let finished: Vec<String> = jobs
            .iter()
            .filter(|(_, j)| matches!(j.info.status.as_str(), "completed" | "failed" | "cancelled"))
            .map(|(k, _)| k.clone())
            .collect();
        for id in &finished {
            if let Some(j) = jobs.remove(id) {
                let _ = std::fs::remove_dir_all(&j.temp_dir);
            }
        }
        self.order.lock().unwrap_or_else(|e| e.into_inner()).retain(|id| !finished.contains(id));
    }

    pub fn has_active(&self) -> bool {
        self.jobs
            .lock()
            .map(|j| j.values().any(|e| matches!(e.info.status.as_str(), "queued" | "preparing" | "transcribing")))
            .unwrap_or(false)
    }

    fn cleanup_temp(&self, id: &str) {
        let dir = self.jobs.lock().ok().and_then(|j| j.get(id).map(|e| e.temp_dir.clone()));
        if let Some(d) = dir {
            let _ = std::fs::remove_dir_all(d);
        }
        if let Ok(mut jobs) = self.jobs.lock() {
            if let Some(j) = jobs.get_mut(id) {
                j.chunks.clear();
                j.results.clear();
                j.models.clear();
                j.known = Known::default();
            }
        }
    }
}

impl Default for JobManager {
    fn default() -> Self {
        Self::new()
    }
}

async fn run_job(app: &AppHandle, id: &str) {
    let state = app.state::<AppState>();
    let mgr = &state.jobs;
    let (cancel, status) = {
        let jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
        match jobs.get(id) {
            Some(j) => (j.cancel.clone(), j.info.status.clone()),
            None => return,
        }
    };
    if status != "queued" || cancel.is_cancelled() {
        return;
    }
    let result = process(app, id, &cancel).await;
    let delete_temp = state.settings().ai.delete_temp_audio;
    match result {
        Ok(tid) => {
            if delete_temp {
                mgr.cleanup_temp(id);
            }
            mgr.update(app, id, |i| {
                i.status = "completed".into();
                i.stage = "Done".into();
                i.transcript_id = Some(tid);
            });
            emit(app, events::LIBRARY_CHANGED, ());
        }
        Err(AppError::Cancelled) => {
            mgr.cleanup_temp(id);
            mgr.update(app, id, |i| {
                i.status = "cancelled".into();
                i.stage = "Cancelled".into();
            });
        }
        Err(e) => {
            tracing::warn!("job failed: {}", e.kind());
            mgr.update(app, id, |i| {
                i.status = "failed".into();
                i.stage = "Failed".into();
                i.error = Some(e.to_string());
            });
        }
    }
}

/// Length of one part, below each provider's documented upload limit.
fn chunk_secs(provider: &str) -> u32 {
    match provider {
        "local" => local::FILE_CHUNK_SECS,
        "openai" => openai::FILE_CHUNK_SECS,
        "groq" => compat::GROQ_CHUNK_SECS,
        "huggingface" => hosted::HF_CHUNK_SECS,
        "cloudflare" => hosted::CF_CHUNK_SECS,
        "qwen" => qwen::FILE_CHUNK_SECS,
        _ => gemini::FILE_CHUNK_SECS,
    }
}

/// Recognises one part on this PC. Only one file is recognised at a time, with one thread, whatever the job limit.
async fn local_chunk(
    dir: SpeechDir,
    model: &str,
    path: &Path,
    cancel: &CancellationToken,
) -> AppResult<FileTranscription> {
    static ONE: Semaphore = Semaphore::const_new(1);
    let permit = tokio::select! {
        p = ONE.acquire() => p.map_err(|_| AppError::Internal("local engine queue closed".into()))?,
        _ = cancel.cancelled() => return Err(AppError::Cancelled),
    };
    let (model, path, c) = (model.to_string(), path.to_path_buf(), cancel.clone());
    let res =
        tauri::async_runtime::spawn_blocking(move || local::transcribe_wav(&dir, &model, &path, &|| c.is_cancelled()))
            .await
            .map_err(|_| AppError::Internal("the local speech engine crashed".into()))?;
    drop(permit);
    res
}

/// Longest pause for a limit that counts per minute.
const SHORT_LIMIT: Duration = Duration::from_secs(75);

fn at_limit(e: &ProviderError) -> bool {
    matches!(e.kind, ProviderErrorKind::RateLimited | ProviderErrorKind::Quota)
}

/// Another model may manage what this one refuses: each has its own limits, and takes other files.
fn next_model_may_help(kind: ProviderErrorKind) -> bool {
    use ProviderErrorKind::*;
    matches!(
        kind,
        RateLimited | Quota | ModelUnavailable | BadRequest | Forbidden | Malformed | Refused | Server | Timeout
    )
}

/// What to do after no model could take a part: wait a moment (`Ok`), or give up with this error.
fn after_limits(
    last: Option<ProviderError>,
    soonest: Option<Duration>,
    waits: u32,
    (done, total): (usize, usize),
    now: chrono::DateTime<chrono::Local>,
) -> Result<Duration, ProviderError> {
    let Some(soonest) = soonest else {
        return Err(last.unwrap_or_else(|| ProviderError::malformed("gemini", "no model")));
    };
    if soonest <= SHORT_LIMIT && waits < 3 {
        return Ok(soonest + Duration::from_secs(1));
    }
    // Google counts days by US Pacific time; 8:00 UTC is midnight there in winter and 1 AM in summer.
    let utc = now.with_timezone(&chrono::Utc);
    let today = utc.date_naive().and_hms_opt(8, 0, 0).map(|t| t.and_utc()).unwrap_or(utc);
    let reset = if today > utc { today } else { today + chrono::Duration::days(1) };
    let at = reset.with_timezone(&chrono::Local).format("%-I:%M %p");
    Err(ProviderError::new(
        "gemini",
        ProviderErrorKind::Quota,
        format!(
            "The free limit of every Gemini model that can transcribe files is used up for now. {done} of {total} parts are \
             finished and kept. Daily limits start again at about {at}: press Retry then. To go on now, choose another \
             provider under \"Transcribe with\" (Offline has no limits), then press Retry."
        ),
    ))
}

/// Why no model took a part.
#[derive(Debug)]
enum Stopped {
    /// No other model can help: a wrong key, no connection.
    For(ProviderError),
    /// The last error, and how long the first model at its limit still rests.
    Tried(Option<ProviderError>, Option<Duration>),
}

/// Asks the chosen model first and the others after it, leaving out those at their limit. `note` gets a sentence when
/// another one takes over.
async fn first_model<T, A, F>(
    models: &[&str],
    health: &Health,
    note: impl Fn(String),
    ask: A,
) -> Result<(T, String), Stopped>
where
    A: Fn(String) -> F,
    F: std::future::Future<Output = Result<T, ProviderError>>,
{
    let (mut last, mut soonest): (Option<ProviderError>, Option<Duration>) = (None, None);
    let mut sooner = |rest: Duration| soonest = Some(soonest.map_or(rest, |s: Duration| s.min(rest)));
    let mut limited = false;
    for (i, model) in models.iter().enumerate() {
        if let Some(rest) = health.rests(model) {
            sooner(rest);
            limited = true;
            continue;
        }
        if i > 0 {
            let why = if limited { "is at its limit" } else { "could not take this part" };
            note(format!("{} {why}, so {model} goes on.", models[0]));
        }
        match ask(model.to_string()).await {
            Ok(done) => return Ok((done, model.to_string())),
            Err(e) => {
                tracing::info!("file part: {model} failed ({})", e.kind.as_str());
                if at_limit(&e) {
                    health.limited(model, &e);
                    sooner(health.rests(model).unwrap_or_default());
                    limited = true;
                } else if !next_model_may_help(e.kind) {
                    return Err(Stopped::For(e));
                }
                last = Some(e);
            }
        }
    }
    Err(Stopped::Tried(last, soonest))
}

/// One part with Gemini, with a pause when the limits only count per minute.
async fn gemini_part(
    note: impl Fn(String),
    key: &str,
    chosen: &str,
    bytes: &[u8],
    opts: &TranscriptionOptions,
    known: Option<&Known>,
    parts: (usize, usize),
) -> Result<(FileTranscription, String), ProviderError> {
    let (health, models) = (Health::shared(), gemini::file_models(chosen));
    let mut waits = 0;
    loop {
        let ask = |model: String| async move {
            with_retries(2, || gemini::transcribe_file(key, &model, bytes.to_vec(), opts, known)).await
        };
        let (last, soonest) = match first_model(&models, &health, &note, ask).await {
            Ok(done) => return Ok(done),
            Err(Stopped::For(e)) => return Err(e),
            Err(Stopped::Tried(last, soonest)) => (last, soonest),
        };
        let wait = after_limits(last, soonest, waits, parts, chrono::Local::now())?;
        waits += 1;
        note(format!("Gemini's limit per minute is reached. It goes on by itself in {} s.", wait.as_secs()));
        tokio::time::sleep(wait).await;
    }
}

async fn process(app: &AppHandle, id: &str, cancel: &CancellationToken) -> AppResult<String> {
    let state = app.state::<AppState>();
    let mgr = &state.jobs;
    let settings = state.settings();
    let (info, temp_dir, have_chunks) = {
        let jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let j = jobs.get(id).ok_or_else(|| AppError::NotFound("Job not found".into()))?;
        (j.info.clone(), j.temp_dir.clone(), !j.chunks.is_empty())
    };
    let source = PathBuf::from(&info.source_path);
    let provider = info.provider.clone();
    let is_local = provider == "local";
    let key = if is_local { String::new() } else { security::require_key(SecretProvider::parse(&provider)?)? };
    let chunk_secs = chunk_secs(&provider);

    if !have_chunks {
        mgr.update(app, id, |i| {
            i.status = "preparing".into();
            i.stage = "Preparing audio".into();
        });
        if !source.is_file() {
            return Err(AppError::Media("The source file no longer exists.".into()));
        }
        std::fs::create_dir_all(&temp_dir)?;
        let normalized = temp_dir.join("audio.wav");
        let is_wav =
            source.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("wav")).unwrap_or(false);
        let mut done_natively = false;
        if is_wav {
            let (src, dst, c) = (source.clone(), normalized.clone(), cancel.clone());
            let r = tauri::async_runtime::spawn_blocking(move || wav::normalize_wav(&src, &dst, &|| c.is_cancelled()))
                .await
                .map_err(|_| AppError::Internal("audio conversion crashed".into()))?;
            match r {
                Ok(ms) => {
                    done_natively = true;
                    mgr.update(app, id, |i| i.duration_ms = Some(ms));
                }
                Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                Err(e) => tracing::info!("native WAV read failed ({}), trying FFmpeg", e.kind()),
            }
        }
        // Android has no FFmpeg: the phone's own decoders turn the file into a WAV first.
        #[cfg(target_os = "android")]
        if !done_natively {
            mgr.update(app, id, |i| i.stage = "Reading media".into());
            let decoded = temp_dir.join("decoded.wav");
            let (src, dst) = (source.to_string_lossy().to_string(), decoded.to_string_lossy().to_string());
            let code = tauri::async_runtime::spawn_blocking(move || crate::phone::imp::decode(&src, &dst))
                .await
                .map_err(|_| AppError::Internal("audio conversion crashed".into()))?;
            match code {
                0 => {}
                1 => return Err(AppError::Media("This file has no audio track to transcribe.".into())),
                _ => {
                    return Err(AppError::Media(
                        "This phone cannot read this file type. Try MP3, M4A, MP4, OGG, FLAC or WAV.".into(),
                    ))
                }
            }
            mgr.update(app, id, |i| i.stage = "Extracting audio".into());
            let (src, dst, c) = (decoded.clone(), normalized.clone(), cancel.clone());
            let ms = tauri::async_runtime::spawn_blocking(move || wav::normalize_wav(&src, &dst, &|| c.is_cancelled()))
                .await
                .map_err(|_| AppError::Internal("audio conversion crashed".into()))??;
            let _ = std::fs::remove_file(&decoded);
            mgr.update(app, id, |i| i.duration_ms = Some(ms));
            done_natively = true;
        }
        if !done_natively {
            let (tools, _) = ffmpeg::locate(settings.media.ffmpeg_dir.as_deref()).ok_or_else(|| {
                AppError::Media(
                    "FFmpeg is required to read this file type but was not found. Install FFmpeg (ffmpeg.exe and ffprobe.exe) \
                     and select its folder in Settings > Media, or import a WAV file."
                        .into(),
                )
            })?;
            mgr.update(app, id, |i| i.stage = "Reading media".into());
            let probe = ffmpeg::probe(&tools, &source).await?;
            if !probe.has_audio {
                return Err(AppError::Media("This file has no audio track to transcribe.".into()));
            }
            mgr.update(app, id, |i| {
                i.stage = "Extracting audio".into();
                i.duration_ms = probe.duration_ms;
            });
            let threads = if state.is_low_resource() { 1 } else { settings.performance.ffmpeg_threads };
            ffmpeg::extract_audio(&tools, &source, &normalized, threads, cancel).await?;
        }
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        mgr.update(app, id, |i| i.stage = "Splitting into chunks".into());
        let (n, td) = (normalized.clone(), temp_dir.clone());
        let chunks = tauri::async_runtime::spawn_blocking(move || wav::chunk_wav(&n, &td, chunk_secs, 5))
            .await
            .map_err(|_| AppError::Internal("chunking crashed".into()))??;
        let _ = std::fs::remove_file(&normalized);
        if chunks.is_empty() {
            return Err(AppError::Media("The audio is empty.".into()));
        }
        let total = chunks.len();
        {
            let mut jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(j) = jobs.get_mut(id) {
                j.chunks = chunks;
                j.results.clear();
                j.models.clear();
                j.known = Known::default();
            }
        }
        mgr.update(app, id, |i| {
            i.chunks_total = total;
            i.chunks_done = 0;
        });
    }

    let style = file_style(&state.db, &settings);
    let mut opts =
        TranscriptionOptions::new(&settings.voice.language, style.learned.vocabulary(&settings.voice.vocabulary));
    opts.latin = style.latin && style.translate.is_none();
    // The model that did the last part is the best guess for the time of the next one.
    let mut speed_key = format!("{provider}/{}", info.model);
    let remember = |res: FileTranscription, model: &str, pcm: Option<&[u8]>| {
        let mut jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(j) = jobs.get_mut(id) {
            if let Some(pcm) = pcm {
                j.known.learn(&res.turns, pcm);
            }
            if !j.models.iter().any(|m| m == model) {
                j.models.push(model.to_string());
            }
            j.results.push(res);
        }
    };
    loop {
        let next = {
            let jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let j = jobs.get(id).ok_or_else(|| AppError::NotFound("Job not found".into()))?;
            (j.results.len() < j.chunks.len()).then(|| {
                let idx = j.results.len();
                let audio_left: i64 = j.chunks[idx..].iter().map(|c| c.end_ms - c.start_ms).sum();
                (idx, j.chunks.len(), j.chunks[idx].clone(), audio_left)
            })
        };
        let Some((idx, total, chunk, audio_left)) = next else { break };
        let part_started = std::time::Instant::now();
        let expected = job_speed::expected_ms(&state.db, &speed_key, audio_left);
        mgr.update(app, id, |i| {
            i.part_started_at = Some(chrono::Utc::now().timestamp_millis());
            i.expected_ms = expected;
            i.status = "transcribing".into();
            i.stage = format!(
                "Transcribing part {} of {total} with {}",
                idx + 1,
                crate::transcription::types::display_name(&provider)
            );
        });
        if is_local {
            let res = local_chunk(SpeechDir(state.paths.speech_dir.clone()), &info.model, &chunk.path, cancel).await?;
            remember(res, &info.model, None);
            job_speed::record(&state.db, &speed_key, chunk.end_ms - chunk.start_ms, part_started.elapsed());
            mgr.update(app, id, |i| i.chunks_done = idx + 1);
            continue;
        }
        let bytes = tokio::fs::read(&chunk.path).await?;
        let region = settings.ai.place(&provider);
        let known = (settings.media.speakers && provider == "gemini").then(|| {
            let jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
            jobs.get(id).map(|j| j.known.clone()).unwrap_or_default()
        });
        if provider == "gemini" {
            let known = known.as_ref();
            let note = |text: String| mgr.update(app, id, |i| i.note = Some(text.clone()));
            let part = gemini_part(note, &key, &info.model, &bytes, &opts, known, (idx, total));
            let (res, model) = tokio::select! {
                r = part => r?,
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
            };
            remember(res, &model, known.map(|_| wav::pcm_of(&bytes)));
            speed_key = format!("{provider}/{model}");
        } else {
            let (p, k, m, o) = (provider.clone(), key.clone(), info.model.clone(), opts.clone());
            let fut = with_retries(3, || {
                let (p, k, m, o, b) = (p.clone(), k.clone(), m.clone(), o.clone(), bytes.clone());
                async move {
                    match p.as_str() {
                        "openai" => openai::transcribe_file(&k, &m, b, &o).await,
                        "groq" => compat::groq_transcribe(&k, &m, b, &o).await,
                        "huggingface" => hosted::hf_transcribe(&k, &m, b, &o).await,
                        "cloudflare" => hosted::cf_transcribe(&k, region, &m, &b, &o).await,
                        _ => qwen::transcribe_file(&k, &m, b, &o, region).await,
                    }
                }
            });
            let res = tokio::select! {
                r = fut => r?,
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
            };
            remember(res, &info.model, None);
        }
        job_speed::record(&state.db, &speed_key, chunk.end_ms - chunk.start_ms, part_started.elapsed());
        mgr.update(app, id, |i| i.chunks_done = idx + 1);
    }
    mgr.update(app, id, |i| {
        i.part_started_at = None;
        i.expected_ms = None;
        i.note = None;
    });

    // Join chunk results in order; shift provider timestamps by each chunk's offset.
    let (chunks, mut results, models) = {
        let jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let j = jobs.get(id).ok_or_else(|| AppError::NotFound("Job not found".into()))?;
        (j.chunks.clone(), j.results.clone(), j.models.join(", "))
    };
    if let ([only], true) = (&mut results[..], settings.media.speakers) {
        if only.turns.is_empty() {
            only.turns = speakers::from_segments(only);
        }
    }
    let combined = combine(&chunks, &results);
    let duration = chunks.last().map(|c| c.end_ms);
    let language = combined.language.clone().or_else(|| {
        let found = crate::language::detect(&combined.text, &opts.languages);
        (!found.is_empty()).then(|| found.join(", "))
    });
    let text = combined.text.clone();
    let words = usage::word_count(&text);
    let done = usage::Entry {
        source: &info.source_type,
        provider: &provider,
        languages: &crate::language::of_transcript(language.as_deref(), &text, false),
        words,
        duration_ms: duration.unwrap_or(0),
        translated: style.translate.is_some(),
    };
    if let Err(e) = usage::record(&state.db, &done, &HashMap::new()) {
        tracing::warn!("statistics not saved: {e}");
    }
    let tid = transcripts::insert_completed(
        &state.db,
        &NewTranscript {
            title: info.title.clone(),
            source_type: info.source_type.clone(),
            source_id: info.source_id.clone(),
            source_path: Some(info.source_path.clone()),
            text: combined.text,
            detected_language: language,
            provider: provider.clone(),
            model: models,
            duration_ms: duration,
            segments: combined.segments,
        },
    )?;
    // The transcript is safe from here on: what follows only adds a second version.
    match second_version(app, id, &provider, &key, &settings, &style, &text, cancel).await {
        Ok(Some(better)) => transcripts::accept_enhanced(&state.db, &tid, &better)?,
        Ok(None) => {}
        Err(message) => {
            events::notice(app, "warning", format!("\"{}\" was transcribed and saved. {message}", info.title))
        }
    }
    Ok(tid)
}

fn file_style(db: &Db, settings: &AppSettings) -> Style {
    let m = &settings.media;
    Style::new(
        m.correct.then_some("full"),
        &m.translate_to,
        &m.script,
        learned::load(db).unwrap_or_default(),
        &crate::transcription::types::split_languages(&settings.voice.language),
        &settings.voice.vocabulary,
    )
}

/// The corrected, translated or respelled version of a finished transcript. `Ok(None)`: nothing to add. An error is a
/// message for the user; the transcript itself is already saved.
#[allow(clippy::too_many_arguments)]
async fn second_version(
    app: &AppHandle,
    id: &str,
    provider: &str,
    key: &str,
    settings: &AppSettings,
    style: &Style,
    text: &str,
    cancel: &CancellationToken,
) -> Result<Option<String>, String> {
    let here = style.on_this_pc(text);
    let changed_here = || Ok((here != text).then(|| here.clone()));
    // Gemini was already asked for English letters while transcribing.
    let letters_left = style.latin && crate::language::latin_share(&here) < 0.98;
    let correct = style.level != smart::Level::Keep;
    if text.trim().is_empty() || !(correct || style.translate.is_some() || letters_left) {
        return changed_here();
    }
    let keep_here = |why: &str| -> Result<Option<String>, String> {
        // The part done on this PC is still worth having when nothing was to be translated.
        if style.translate.is_none() && here != text {
            return Ok(Some(here.clone()));
        }
        Err(why.to_string())
    };
    let writer = if settings.media.writer.is_empty() { provider } else { settings.media.writer.as_str() };
    if writer == "local" {
        return keep_here(
            "Offline models cannot translate or correct it. Choose who corrects and translates on the Transcribe Files \
             page, for example your ChatGPT plan.",
        );
    }
    if !settings.ai.enhancement_enabled {
        return keep_here("It was not changed further, because AI text enhancement is turned off under AI Providers.");
    }
    let model = |p: &str, key: &str| TextModel::new(p, key, settings.ai.model_for(p, "text"), settings.ai.place(p));
    let own = model(provider, key);
    let chosen = if writer == provider {
        own
    } else {
        match SecretProvider::parse(writer).and_then(security::read_key) {
            Ok(Some(key)) => model(writer, &key).map(|m| m.with_help(own)),
            _ => {
                return keep_here(&format!(
                    "{} is chosen for correcting and translating, but it is not connected.",
                    crate::transcription::types::display_name(writer)
                ))
            }
        }
    };
    let Some(model) = chosen else {
        return keep_here("Choose a text model for this provider under AI Providers to translate or correct files.");
    };
    let mgr = &app.state::<AppState>().jobs;
    let doing = match style.translate.as_deref().and_then(crate::language::target) {
        Some((name, _)) => format!("Translating into {name}"),
        None if correct => "Correcting the text".to_string(),
        None => "Writing it in English letters".to_string(),
    };
    let progress = |done: usize, total: usize| {
        mgr.update(app, id, |i| i.stage = format!("{doing}: part {} of {total}", done + 1));
    };
    let heard = style.learned.apply(text);
    let result = tokio::select! {
        r = smart::rewrite(&model, style, &heard, progress) => r,
        _ = cancel.cancelled() => return Err("The rest was cancelled.".into()),
    };
    match result {
        Ok((better, 0)) => Ok((better != text).then_some(better)),
        Ok((better, kept)) => {
            events::notice(app, "warning", format!("{kept} part(s) of a transcript stayed as they were recognised."));
            Ok((better != text).then_some(better))
        }
        Err(e) => Err(format!("{doing} did not work, so it has the original text only. {e}")),
    }
}

pub struct Combined {
    pub text: String,
    pub segments: Vec<NewSegment>,
    pub language: Option<String>,
}

/// Joins chunk transcripts. Timestamps are kept only if every chunk returned real segments;
/// otherwise no segments are stored (subtitle export is then disabled, never faked).
pub fn combine(chunks: &[WavChunk], results: &[FileTranscription]) -> Combined {
    let mut text = String::new();
    let turns: Vec<_> = results.iter().flat_map(|r| r.turns.iter().cloned()).collect();
    // A part without speech has no turns and no text.
    if !turns.is_empty() && results.iter().all(|r| !r.turns.is_empty() || r.text.trim().is_empty()) {
        text = speakers::write(&turns);
    } else {
        for r in results {
            let piece = join_piece(text.chars().last(), &r.text);
            text.push_str(&piece);
        }
    }
    // A part without speech needs no times.
    let timed = |r: &FileTranscription| !r.segments.is_empty() || r.text.trim().is_empty();
    let all_timed = results.iter().any(|r| !r.segments.is_empty()) && results.iter().all(timed);
    let segments = if all_timed {
        chunks
            .iter()
            .zip(results)
            .flat_map(|(c, r)| {
                r.segments.iter().map(move |s| NewSegment {
                    text: s.text.clone(),
                    start_ms: Some(c.start_ms + s.start_ms),
                    end_ms: Some(c.start_ms + s.end_ms),
                    speaker: s.speaker.clone(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let language = results.iter().find_map(|r| r.language.clone());
    Combined { text, segments, language }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcription::types::TimedSegment;

    fn chunk(s: i64, e: i64) -> WavChunk {
        WavChunk { path: PathBuf::from("x.wav"), start_ms: s, end_ms: e }
    }

    #[test]
    fn job_limit_follows_settings_without_a_restart() {
        assert_eq!(job_limit(1, false), 1);
        assert_eq!(job_limit(2, false), 2);
        assert_eq!(job_limit(2, true), 1, "low-resource mode always runs one file at a time");
        assert_eq!(job_limit(0, false), 1);

        let sem = Arc::new(Semaphore::new(JOB_PERMITS as usize));
        // Limit 2: two jobs run side by side, a third waits.
        let a = sem.clone().try_acquire_many_owned(permits_per_job(2)).unwrap();
        let b = sem.clone().try_acquire_many_owned(permits_per_job(2)).unwrap();
        assert!(sem.clone().try_acquire_many_owned(permits_per_job(2)).is_err());
        // Setting lowered to 1 while two jobs run: the next job waits for both to finish, then runs alone.
        assert!(sem.clone().try_acquire_many_owned(permits_per_job(1)).is_err());
        drop(a);
        assert!(sem.clone().try_acquire_many_owned(permits_per_job(1)).is_err());
        drop(b);
        let c = sem.clone().try_acquire_many_owned(permits_per_job(1)).unwrap();
        // Setting raised back to 2 while one exclusive job runs: the next job still waits for it.
        assert!(sem.clone().try_acquire_many_owned(permits_per_job(2)).is_err());
        drop(c);
        assert!(sem.clone().try_acquire_many_owned(permits_per_job(2)).is_ok());
    }

    #[tokio::test]
    async fn another_model_goes_on_when_one_is_at_its_limit() {
        let health = Health::default();
        let notes = Mutex::new(Vec::new());
        let asked = Mutex::new(Vec::new());
        let note = |n: String| notes.lock().unwrap().push(n);
        let quota = || ProviderError::new("gemini", ProviderErrorKind::Quota, "x");
        let models = ["chosen", "second", "third"];
        // The owner's case of 2026-12-12: the quota of the chosen model is used up.
        let ask = |m: String| {
            asked.lock().unwrap().push(m.clone());
            async move {
                if m == "chosen" {
                    Err(quota())
                } else {
                    Ok(m.len())
                }
            }
        };
        let (_, model) = first_model(&models, &health, note, ask).await.unwrap();
        assert_eq!(model, "second");
        assert_eq!(*notes.lock().unwrap(), ["chosen is at its limit, so second goes on."]);
        // The next part does not ask the first one again.
        first_model(&models, &health, note, ask).await.unwrap();
        assert_eq!(*asked.lock().unwrap(), ["chosen", "second", "second"]);
        // A wrong key is the same for every model.
        let wrong = |_| async { Err::<(), _>(ProviderError::new("gemini", ProviderErrorKind::Auth, "key")) };
        let stopped = first_model(&models, &Health::default(), note, wrong).await.unwrap_err();
        assert!(matches!(stopped, Stopped::For(e) if e.kind == ProviderErrorKind::Auth));
        // Everything used up.
        let none = |_| async { Err::<(), _>(quota()) };
        let stopped = first_model(&models, &health, note, none).await.unwrap_err();
        assert!(matches!(stopped, Stopped::Tried(Some(_), Some(rest)) if !rest.is_zero()));
    }

    #[test]
    fn a_used_up_limit_is_explained_with_what_is_kept() {
        use chrono::TimeZone;
        let now = chrono::Local.with_ymd_and_hms(2026, 12, 12, 22, 0, 0).unwrap();
        let quota = || Some(ProviderError::new("gemini", ProviderErrorKind::Quota, "x"));
        // A limit per minute: wait, but not for ever.
        let wait = after_limits(quota(), Some(Duration::from_secs(40)), 0, (1, 4), now).unwrap();
        assert_eq!(wait.as_secs(), 41);
        assert!(after_limits(quota(), Some(Duration::from_secs(40)), 3, (1, 4), now).is_err());
        // A limit per day.
        let e = after_limits(quota(), Some(Duration::from_secs(1800)), 0, (1, 4), now).unwrap_err();
        assert!(e.message.contains("1 of 4 parts are finished and kept") && e.message.contains("Retry"), "{e}");
        let reset = chrono::Utc.with_ymd_and_hms(2026, 12, 13, 8, 0, 0).unwrap().with_timezone(&chrono::Local);
        assert!(e.message.contains(&reset.format("%-I:%M %p").to_string()), "{e}");
        // No limit involved: the provider's own words.
        let other = ProviderError::new("gemini", ProviderErrorKind::Refused, "blocked");
        assert_eq!(after_limits(Some(other.clone()), None, 0, (0, 1), now).unwrap_err(), other);
        assert!(next_model_may_help(ProviderErrorKind::Quota) && !next_model_may_help(ProviderErrorKind::Auth));
        assert!(!next_model_may_help(ProviderErrorKind::Network), "no connection: no model can help");
    }

    #[test]
    fn combine_offsets_timestamps_in_order() {
        let chunks = vec![chunk(0, 600_000), chunk(600_000, 900_000)];
        let results = vec![
            FileTranscription {
                text: "First part.".into(),
                segments: vec![TimedSegment { text: "First part.".into(), start_ms: 0, end_ms: 2000, speaker: None }],
                language: Some("en".into()),
                turns: vec![],
            },
            FileTranscription {
                text: "Second part.".into(),
                segments: vec![TimedSegment {
                    text: "Second part.".into(),
                    start_ms: 500,
                    end_ms: 1500,
                    speaker: None,
                }],
                language: None,
                turns: vec![],
            },
        ];
        let c = combine(&chunks, &results);
        assert_eq!(c.text, "First part. Second part.");
        assert_eq!(c.segments.len(), 2);
        assert_eq!(c.segments[1].start_ms, Some(600_500));
        assert_eq!(c.language.as_deref(), Some("en"));
    }

    #[test]
    fn combine_names_the_speakers_of_the_whole_recording() {
        let part = |turns: &[(&str, &str)]| FileTranscription {
            text: turns.iter().map(|t| t.1).collect::<Vec<_>>().join(" "),
            segments: vec![],
            language: None,
            turns: turns
                .iter()
                .map(|(s, t)| speakers::Turn { speaker: s.to_string(), text: t.to_string(), at_ms: None })
                .collect(),
        };
        let chunks = vec![chunk(0, 1000), chunk(1000, 2000), chunk(2000, 3000)];
        // One voice in each part, and a silent part: still two people in the recording.
        let results =
            [part(&[("Speaker 1", "Hello.")]), part(&[]), part(&[("Speaker 2", "Hi."), ("Speaker 2", "So?")])];
        assert_eq!(combine(&chunks, &results).text, "Speaker 1: Hello.\n\nSpeaker 2: Hi. So?");
    }

    #[test]
    fn combine_drops_partial_timestamps() {
        let chunks = vec![chunk(0, 1000), chunk(1000, 2000)];
        let results = vec![
            FileTranscription {
                text: "a".into(),
                segments: vec![TimedSegment { text: "a".into(), start_ms: 0, end_ms: 900, speaker: None }],
                language: None,
                turns: vec![],
            },
            FileTranscription { text: "b".into(), segments: vec![], language: None, turns: vec![] },
        ];
        let c = combine(&chunks, &results);
        assert!(c.segments.is_empty());
        assert_eq!(c.text, "a b");
    }
}
