//! Typed events emitted to the frontend. Payloads carry state, progress and text only:
//! never audio buffers, never secrets.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

pub const AUDIO_LEVEL: &str = "audio-level";
pub const RECORDING_STATE: &str = "recording-state";
pub const DICTATION_STATE: &str = "dictation-state";
pub const DICTATION_PAUSED: &str = "dictation-paused";
pub const TRANSCRIPTION_PARTIAL: &str = "transcription-partial";
pub const TRANSCRIPTION_FINAL: &str = "transcription-final";
pub const DICTATION_METRICS: &str = "dictation-metrics";
pub const JOB_PROGRESS: &str = "job-progress";
pub const PROVIDER_ERROR: &str = "provider-error";
pub const NOTICE: &str = "app-notice";
pub const USAGE_CHANGED: &str = "usage-changed";
pub const TRANSLATION_PROGRESS: &str = "translation-progress";
pub const LIBRARY_CHANGED: &str = "library-changed";
pub const LOCAL_INSTALL: &str = "local-install-progress";
pub const CLOSE_REQUESTED: &str = "close-requested";
/// The internet connection was lost (false) or is back (true).
pub const CONNECTION: &str = "connection-changed";
/// The tray menu asks the main window for a page.
pub const OPEN_PAGE: &str = "open-page";
/// The account, syncing or a connection of accounts changed.
pub const CLOUD_CHANGED: &str = "cloud-changed";
/// A newer version was found, or its reminder was put off.
pub const UPDATE_CHANGED: &str = "update-changed";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LevelPayload {
    pub source: &'static str,
    pub rms: f32,
    pub peak: f32,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NoticePayload {
    pub level: &'static str,
    pub message: String,
}

pub fn emit<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    if let Err(e) = app.emit(event, payload) {
        tracing::warn!("failed to emit {event}: {e}");
    }
}

/// For frequent, replaceable updates (audio levels, unconfirmed words): only windows that are on screen get them, so
/// a window hidden in the tray costs nothing. The windows listen for these events under their own label.
pub fn emit_visible<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    let hidden = app.state::<crate::state::AppState>().main_hidden.load(std::sync::atomic::Ordering::Relaxed);
    for (label, shown) in [("main", !hidden), (crate::widget::LABEL, crate::widget::is_on_screen())] {
        if shown {
            if let Err(e) = app.emit_to(tauri::EventTarget::webview_window(label), event, payload.clone()) {
                tracing::warn!("failed to emit {event}: {e}");
            }
        }
    }
}

pub fn notice(app: &AppHandle, level: &'static str, message: impl Into<String>) {
    let message = message.into();
    // On the phone Voiscription is usually behind another app while the dot is used: problems are shown over it too.
    if cfg!(target_os = "android") && matches!(level, "warning" | "error") {
        crate::phone::toast(&message);
    }
    emit(app, NOTICE, NoticePayload { level, message });
}
