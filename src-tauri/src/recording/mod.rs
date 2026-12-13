//! Recording Studio sessions: microphone -> WAV (PCM16 mono at the device rate).
//! The file is written as `<name>.partial.wav` and renamed when finalized, so an interrupted
//! recording never masquerades as a complete one.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::audio::capture::{self, CaptureConfig, CaptureHandle};
use crate::error::{AppError, AppResult};
use crate::events::{self, emit, notice};
use crate::paths::sanitize_file_stem;
use crate::state::AppState;
use crate::storage::recordings::{self, NewRecording, Recording};

pub struct RecordingSession {
    pub id: String,
    pub title: String,
    pub partial_path: PathBuf,
    pub final_path: PathBuf,
    pub capture: CaptureHandle,
    pub started: Instant,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatus {
    /// "idle" | "recording" | "paused"
    pub state: &'static str,
    pub id: Option<String>,
    pub title: Option<String>,
    pub duration_ms: u64,
    pub device: Option<String>,
    pub sample_rate: Option<u32>,
    pub dropped_chunks: u64,
}

pub fn recordings_dir(state: &AppState) -> PathBuf {
    state
        .settings()
        .recording
        .folder
        .filter(|f| !f.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| state.paths.default_recordings_dir.clone())
}

pub fn status(state: &AppState) -> RecordingStatus {
    let guard = state.recording.lock();
    match guard.as_ref().ok().and_then(|g| g.as_ref()) {
        Some(s) => RecordingStatus {
            state: if s.capture.is_paused() { "paused" } else { "recording" },
            id: Some(s.id.clone()),
            title: Some(s.title.clone()),
            duration_ms: s.capture.duration_ms(),
            device: Some(s.capture.info.device_name.clone()),
            sample_rate: Some(s.capture.info.sample_rate),
            dropped_chunks: s.capture.dropped_chunks(),
        },
        None => RecordingStatus {
            state: "idle",
            id: None,
            title: None,
            duration_ms: 0,
            device: None,
            sample_rate: None,
            dropped_chunks: 0,
        },
    }
}

fn unique_path(dir: &Path, stem: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.wav"));
    let mut n = 2;
    while p.exists() || p.with_extension("partial.wav").exists() {
        p = dir.join(format!("{stem} ({n}).wav"));
        n += 1;
    }
    p
}

pub fn start(app: &AppHandle, title: Option<String>) -> AppResult<RecordingStatus> {
    let state = app.state::<AppState>();
    state.stop_monitor();
    state.ensure_mic_free("recording")?;
    {
        let guard = state.recording.lock().map_err(|_| AppError::Internal("state lock".into()))?;
        if guard.is_some() {
            return Err(AppError::Busy("A recording is already in progress.".into()));
        }
    }
    let settings = state.settings();
    let dir = recordings_dir(&state);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Io(format!("cannot use the recordings folder: {e}")))?;
    // Allow the frontend's <audio> element to play files from this folder (asset protocol).
    let _ = app.asset_protocol_scope().allow_directory(&dir, false);

    let default_title = format!("Recording {}", chrono::Local::now().format("%Y-%m-%d %H-%M-%S"));
    let title = title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or(default_title);
    let title: String = title.chars().take(200).collect();
    let final_path = unique_path(&dir, &sanitize_file_stem(&title));
    let partial_path = final_path.with_extension("partial.wav");

    let level_app = app.clone();
    let err_app = app.clone();
    let interval = if state.is_low_resource() { 120 } else { 50 };
    let capture = capture::start(CaptureConfig {
        device_id: settings.audio.input_device_id.clone(),
        auto_fallback: settings.audio.auto_fallback,
        side: settings.audio.side(),
        wav_path: Some(partial_path.clone()),
        stream: None,
        level_interval_ms: interval,
        on_level: Some(Box::new(move |rms, peak| {
            events::emit_visible(
                &level_app,
                events::AUDIO_LEVEL,
                events::LevelPayload { source: "recording", rms, peak },
            );
        })),
        on_error: Some(std::sync::Arc::new(move |msg: String| {
            tracing::warn!("microphone error while recording: {msg}");
            let app2 = err_app.clone();
            tauri::async_runtime::spawn(async move {
                notice(&app2, "error", "The microphone stopped working. The recording was saved up to this point.");
                let _ = tauri::async_runtime::spawn_blocking(move || stop(&app2)).await;
            });
        })),
    })?;
    if capture.info.fell_back_to_default {
        notice(
            app,
            "warning",
            format!(
                "Selected microphone unavailable; recording from the default device ({}).",
                capture.info.device_name
            ),
        );
    }
    let id = crate::storage::db::new_id();
    *state.recording.lock().map_err(|_| AppError::Internal("state lock".into()))? =
        Some(RecordingSession { id, title, partial_path, final_path, capture, started: Instant::now() });
    let st = status(&state);
    emit(app, events::RECORDING_STATE, st.clone());
    Ok(st)
}

pub fn set_paused(app: &AppHandle, paused: bool) -> AppResult<RecordingStatus> {
    let state = app.state::<AppState>();
    {
        let guard = state.recording.lock().map_err(|_| AppError::Internal("state lock".into()))?;
        let s = guard.as_ref().ok_or_else(|| AppError::Validation("No recording in progress.".into()))?;
        s.capture.set_paused(paused);
    }
    let st = status(&state);
    emit(app, events::RECORDING_STATE, st.clone());
    Ok(st)
}

/// Stops and saves. Blocking (joins audio threads): call from a blocking context.
pub fn stop(app: &AppHandle) -> AppResult<Option<Recording>> {
    let state = app.state::<AppState>();
    let session = state.recording.lock().map_err(|_| AppError::Internal("state lock".into()))?.take();
    let Some(s) = session else {
        return Ok(None);
    };
    let outcome = s.capture.stop();
    emit(app, events::RECORDING_STATE, status(&state));
    if let Some(err) = &outcome.error {
        tracing::warn!("recording finished with error: {err}");
    }
    let Some(_) = outcome.wav_path else {
        let _ = std::fs::remove_file(&s.partial_path);
        return Err(AppError::Audio(outcome.error.unwrap_or_else(|| "The recording could not be saved.".into())));
    };
    if outcome.frames_written == 0 {
        let _ = std::fs::remove_file(&s.partial_path);
        return Err(AppError::Audio(
            "No audio was captured. Check the microphone and its Windows privacy setting.".into(),
        ));
    }
    std::fs::rename(&s.partial_path, &s.final_path)
        .map_err(|e| AppError::Io(format!("could not finalize the recording: {e}")))?;
    let size = std::fs::metadata(&s.final_path).map(|m| m.len() as i64).unwrap_or(0);
    let path_str = s.final_path.to_string_lossy().to_string();
    recordings::insert(
        &state.db,
        &NewRecording {
            id: &s.id,
            title: &s.title,
            file_path: &path_str,
            duration_ms: outcome.duration_ms as i64,
            sample_rate: outcome.sample_rate as i64,
            channels: 1,
            file_size_bytes: size,
        },
    )?;
    if outcome.dropped_chunks > 0 {
        notice(
            app,
            "warning",
            "The computer could not keep up for a moment; a little audio may be missing from this recording.",
        );
    }
    emit(app, events::LIBRARY_CHANGED, ());
    Ok(Some(recordings::get(&state.db, &s.id)?))
}

/// Facts read from a repaired WAV header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavFacts {
    pub sample_rate: u32,
    pub channels: u16,
    pub data_bytes: u64,
    pub duration_ms: u64,
}

/// Rewrites the RIFF and `data` sizes of a PCM WAV from the real file length. A recording interrupted by a crash
/// or power loss never had its header finalized, so players would see it as empty. Returns `None` when the file is
/// not a PCM WAV this app writes, or holds no audio. Idempotent.
pub fn repair_wav_header(path: &Path) -> std::io::Result<Option<WavFacts>> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let len = f.metadata()?.len();
    let mut head = vec![0u8; len.min(4096) as usize];
    f.read_exact(&mut head)?;
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Ok(None);
    }
    let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (mut pos, mut fmt) = (12usize, None);
    while pos + 8 <= head.len() {
        let id = &head[pos..pos + 4];
        let size = u32_at(&head, pos + 4) as usize;
        if id == b"fmt " && pos + 8 + 16 <= head.len() {
            let b = &head[pos + 8..];
            fmt = Some((u16_at(b, 2), u32_at(b, 4), u16_at(b, 12)));
        } else if id == b"data" {
            let (channels, sample_rate, block_align) = match fmt {
                Some((c, r, a)) if c > 0 && r > 0 && a > 0 => (c, r, a as u64),
                _ => return Ok(None),
            };
            let data_start = (pos + 8) as u64;
            let data_bytes = (len.saturating_sub(data_start) / block_align) * block_align;
            if data_bytes == 0 {
                return Ok(None);
            }
            f.seek(SeekFrom::Start(4))?;
            f.write_all(&((data_start - 8 + data_bytes) as u32).to_le_bytes())?;
            f.seek(SeekFrom::Start(pos as u64 + 4))?;
            f.write_all(&(data_bytes as u32).to_le_bytes())?;
            f.flush()?;
            let frames = data_bytes / block_align;
            return Ok(Some(WavFacts {
                sample_rate,
                channels,
                data_bytes,
                duration_ms: frames * 1000 / sample_rate as u64,
            }));
        }
        // Chunks are word aligned. A zero or absurd size means a damaged header: stop.
        if size == 0 && id != b"data" {
            return Ok(None);
        }
        pos += 8 + size + (size & 1);
    }
    Ok(None)
}

/// At startup: recordings left as `<name>.partial.wav` by a crash or power loss are repaired, renamed to
/// `<name>.wav` and added to the library with "(recovered)" in the title. Files without audio are left untouched
/// (never deleted). Returns how many were recovered.
pub fn recover_interrupted(state: &AppState) -> usize {
    let dir = recordings_dir(state);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut recovered = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".partial.wav").or_else(|| name.strip_suffix(".PARTIAL.WAV")) else {
            continue;
        };
        let facts = match repair_wav_header(&path) {
            Ok(Some(f)) => f,
            Ok(None) => {
                tracing::warn!("interrupted recording has no usable audio; left in place");
                continue;
            }
            Err(e) => {
                tracing::warn!("interrupted recording could not be repaired: {e}");
                continue;
            }
        };
        let final_path = unique_path(&dir, stem);
        if let Err(e) = std::fs::rename(&path, &final_path) {
            tracing::warn!("interrupted recording could not be renamed: {e}");
            continue;
        }
        let title: String = format!("{stem} (recovered)").chars().take(200).collect();
        let size = std::fs::metadata(&final_path).map(|m| m.len() as i64).unwrap_or(0);
        let path_str = final_path.to_string_lossy().to_string();
        let id = crate::storage::db::new_id();
        match recordings::insert(
            &state.db,
            &NewRecording {
                id: &id,
                title: &title,
                file_path: &path_str,
                duration_ms: facts.duration_ms as i64,
                sample_rate: facts.sample_rate as i64,
                channels: facts.channels as i64,
                file_size_bytes: size,
            },
        ) {
            Ok(()) => recovered += 1,
            Err(e) => tracing::warn!("recovered recording could not be added to the library: {e}"),
        }
    }
    if recovered > 0 {
        tracing::info!("recovered {recovered} interrupted recording(s)");
    }
    recovered
}

/// Cancels and deletes the in-progress file.
pub fn discard(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    let session = state.recording.lock().map_err(|_| AppError::Internal("state lock".into()))?.take();
    if let Some(s) = session {
        let _ = s.capture.stop();
        let _ = std::fs::remove_file(&s.partial_path);
    }
    emit(app, events::RECORDING_STATE, status(&state));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("voiscrption-rec-test-{}", crate::storage::db::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// Writes a finished 16 kHz mono WAV, then zeroes both size fields the way a crash leaves them.
    fn crashed_wav(path: &Path, samples: usize) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..samples {
            w.write_sample(((i % 100) as i16 - 50) * 100).unwrap();
        }
        w.finalize().unwrap();
        let mut bytes = std::fs::read(path).unwrap();
        bytes[4..8].copy_from_slice(&0u32.to_le_bytes());
        let data = bytes.windows(4).position(|w| w == b"data").unwrap();
        bytes[data + 4..data + 8].copy_from_slice(&0u32.to_le_bytes());
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn repairs_a_crashed_recording_header() {
        let p = temp_file("a.partial.wav");
        crashed_wav(&p, 1600);
        let facts = repair_wav_header(&p).unwrap().expect("repairable");
        assert_eq!(facts, WavFacts { sample_rate: 16_000, channels: 1, data_bytes: 3200, duration_ms: 100 });
        let r = hound::WavReader::open(&p).unwrap();
        assert_eq!(r.len(), 1600, "a player now sees every sample");
        drop(r);
        assert_eq!(repair_wav_header(&p).unwrap(), Some(facts), "repair is idempotent");
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn leaves_non_wav_and_empty_files_alone() {
        let p = temp_file("b.partial.wav");
        std::fs::write(&p, b"not a wav file at all").unwrap();
        assert_eq!(repair_wav_header(&p).unwrap(), None);
        crashed_wav(&p, 0);
        assert_eq!(repair_wav_header(&p).unwrap(), None, "no audio: nothing to recover");
        assert!(p.exists(), "never deleted");
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
