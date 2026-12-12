//! Bounded transcription job queue for imported media and recordings.
//! Pipeline: validate -> normalise to mono 16 kHz WAV (native for WAV, FFmpeg otherwise) ->
//! chunk below provider limits at quiet points -> transcribe chunk by chunk (retries for
//! transient errors) -> join in order -> save. Progress is reported by completed chunks.
//! A failed job keeps its finished chunks so "Retry" resumes instead of starting over.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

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
use crate::storage::transcripts::{self, NewSegment, NewTranscript};
use crate::transcription::http::with_retries;
use crate::transcription::local::{self, SpeechDir};
use crate::transcription::types::{FileTranscription, TranscriptionOptions};
use crate::transcription::{compat, gemini, openai, qwen};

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
    pub chunks_done: usize,
    pub chunks_total: usize,
    pub error: Option<String>,
    pub transcript_id: Option<String>,
    pub duration_ms: Option<i64>,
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
            chunks_done: 0,
            chunks_total: 0,
            error: None,
            transcript_id: None,
            duration_ms: None,
        };
        let entry = JobEntry {
            info: info.clone(),
            cancel: CancellationToken::new(),
            chunks: Vec::new(),
            results: Vec::new(),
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

    pub fn retry(&self, app: &AppHandle, id: &str) -> AppResult<()> {
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let j = jobs.get_mut(id).ok_or_else(|| AppError::NotFound("Job not found".into()))?;
            if j.info.status != "failed" {
                return Err(AppError::Validation("Only failed jobs can be retried.".into()));
            }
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
            }
        }
        mgr.update(app, id, |i| {
            i.chunks_total = total;
            i.chunks_done = 0;
        });
    }

    let opts = TranscriptionOptions::new(&settings.voice.language, settings.voice.vocabulary.clone());
    loop {
        let next = {
            let jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let j = jobs.get(id).ok_or_else(|| AppError::NotFound("Job not found".into()))?;
            (j.results.len() < j.chunks.len())
                .then(|| (j.results.len(), j.chunks.len(), j.chunks[j.results.len()].clone()))
        };
        let Some((idx, total, chunk)) = next else { break };
        mgr.update(app, id, |i| {
            i.status = "transcribing".into();
            i.stage = format!(
                "Transcribing part {} of {total} with {}",
                idx + 1,
                crate::transcription::types::display_name(&provider)
            );
        });
        if is_local {
            let res = local_chunk(SpeechDir(state.paths.speech_dir.clone()), &info.model, &chunk.path, cancel).await?;
            {
                let mut jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(j) = jobs.get_mut(id) {
                    j.results.push(res);
                }
            }
            mgr.update(app, id, |i| i.chunks_done = idx + 1);
            continue;
        }
        let bytes = tokio::fs::read(&chunk.path).await?;
        let region = settings.ai.qwen_region.as_str();
        let (p, k, m, o) = (provider.clone(), key.clone(), info.model.clone(), opts.clone());
        let fut = with_retries(3, || {
            let (p, k, m, o, b) = (p.clone(), k.clone(), m.clone(), o.clone(), bytes.clone());
            async move {
                match p.as_str() {
                    "openai" => openai::transcribe_file(&k, &m, b, &o).await,
                    "groq" => compat::groq_transcribe(&k, &m, b, &o).await,
                    "qwen" => qwen::transcribe_file(&k, &m, b, &o, region).await,
                    _ => gemini::transcribe_file(&k, &m, b, &o).await,
                }
            }
        });
        let res = tokio::select! {
            r = fut => r?,
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
        };
        {
            let mut jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(j) = jobs.get_mut(id) {
                j.results.push(res);
            }
        }
        mgr.update(app, id, |i| i.chunks_done = idx + 1);
    }

    // Join chunk results in order; shift provider timestamps by each chunk's offset.
    let (chunks, results) = {
        let jobs = mgr.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let j = jobs.get(id).ok_or_else(|| AppError::NotFound("Job not found".into()))?;
        (j.chunks.clone(), j.results.clone())
    };
    let combined = combine(&chunks, &results);
    let duration = chunks.last().map(|c| c.end_ms);
    let language = combined.language.clone().or_else(|| {
        let found = crate::language::detect(&combined.text, &opts.languages);
        (!found.is_empty()).then(|| found.join(", "))
    });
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
            model: info.model.clone(),
            duration_ms: duration,
            segments: combined.segments,
        },
    )?;
    Ok(tid)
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
    for r in results {
        let piece = join_piece(text.chars().last(), &r.text);
        text.push_str(&piece);
    }
    let all_timed = !results.is_empty() && results.iter().all(|r| !r.segments.is_empty());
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

    #[test]
    fn combine_offsets_timestamps_in_order() {
        let chunks = vec![chunk(0, 600_000), chunk(600_000, 900_000)];
        let results = vec![
            FileTranscription {
                text: "First part.".into(),
                segments: vec![TimedSegment { text: "First part.".into(), start_ms: 0, end_ms: 2000, speaker: None }],
                language: Some("en".into()),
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
            },
        ];
        let c = combine(&chunks, &results);
        assert_eq!(c.text, "First part. Second part.");
        assert_eq!(c.segments.len(), 2);
        assert_eq!(c.segments[1].start_ms, Some(600_500));
        assert_eq!(c.language.as_deref(), Some("en"));
    }

    #[test]
    fn combine_drops_partial_timestamps() {
        let chunks = vec![chunk(0, 1000), chunk(1000, 2000)];
        let results = vec![
            FileTranscription {
                text: "a".into(),
                segments: vec![TimedSegment { text: "a".into(), start_ms: 0, end_ms: 900, speaker: None }],
                language: None,
            },
            FileTranscription { text: "b".into(), segments: vec![], language: None },
        ];
        let c = combine(&chunks, &results);
        assert!(c.segments.is_empty());
        assert_eq!(c.text, "a b");
    }
}
