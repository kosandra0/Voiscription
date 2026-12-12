//! Shared application state managed by Tauri.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use crate::audio::capture::CaptureHandle;
use crate::error::{AppError, AppResult};
use crate::media::jobs::JobManager;
use crate::paths::AppPaths;
use crate::recording::RecordingSession;
use crate::storage::settings::AppSettings;
use crate::storage::Db;
use crate::transcription::live::DictationController;

pub struct AppState {
    pub db: Db,
    pub paths: AppPaths,
    pub settings: RwLock<AppSettings>,
    pub recording: Mutex<Option<RecordingSession>>,
    pub monitor: Mutex<Option<CaptureHandle>>,
    pub dictation: DictationController,
    pub jobs: JobManager,
    pub low_resource: AtomicBool,
    pub main_hidden: AtomicBool,
}

impl AppState {
    pub fn settings(&self) -> AppSettings {
        self.settings.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn is_low_resource(&self) -> bool {
        self.low_resource.load(Ordering::Relaxed)
    }

    /// Only one capture (recording, dictation or mic test) may own the microphone at a time.
    pub fn ensure_mic_free(&self, wanted: &str) -> AppResult<()> {
        let rec = self.recording.lock().map(|r| r.is_some()).unwrap_or(false);
        let mon = self.monitor.lock().map(|m| m.is_some()).unwrap_or(false);
        let dic = self.dictation.is_active();
        match mic_conflict(wanted, rec, mon, dic) {
            Some(what) => Err(AppError::Busy(format!("{what}. Stop it before starting another microphone session."))),
            None => Ok(()),
        }
    }

    /// Stops the microphone test if it is running (it yields to real work).
    pub fn stop_monitor(&self) {
        let handle = self.monitor.lock().ok().and_then(|mut m| m.take());
        if let Some(h) = handle {
            std::thread::spawn(move || {
                let _ = h.stop();
            });
        }
    }
}

/// Which current microphone user blocks `wanted` ("recording", "dictation" or the microphone test), if any.
/// A feature never conflicts with itself here; starting a second recording or dictation is refused by its own code.
fn mic_conflict(wanted: &str, recording: bool, monitor: bool, dictation: bool) -> Option<&'static str> {
    const REC: &str = "A recording is in progress";
    const MON: &str = "The microphone test is running";
    const DIC: &str = "Voice typing is active";
    match wanted {
        "recording" => dictation.then_some(DIC).or(monitor.then_some(MON)),
        "dictation" => recording.then_some(REC).or(monitor.then_some(MON)),
        _ => recording.then_some(REC).or(dictation.then_some(DIC)),
    }
}

#[cfg(test)]
mod tests {
    use super::mic_conflict;

    #[test]
    fn only_one_feature_owns_the_microphone() {
        for wanted in ["recording", "dictation", "monitor"] {
            assert_eq!(mic_conflict(wanted, false, false, false), None, "{wanted} with a free microphone");
        }
        assert_eq!(mic_conflict("recording", false, false, true), Some("Voice typing is active"));
        assert_eq!(mic_conflict("recording", false, true, false), Some("The microphone test is running"));
        assert_eq!(mic_conflict("dictation", true, false, false), Some("A recording is in progress"));
        assert_eq!(mic_conflict("dictation", false, true, false), Some("The microphone test is running"));
        assert_eq!(mic_conflict("monitor", true, false, false), Some("A recording is in progress"));
        assert_eq!(mic_conflict("monitor", false, false, true), Some("Voice typing is active"));
        // Every combination with another user active is refused.
        for (rec, mon, dic) in [(true, true, false), (true, false, true), (false, true, true), (true, true, true)] {
            assert!(mic_conflict("recording", rec, mon, dic).is_some() || !(mon || dic));
            assert!(mic_conflict("dictation", rec, mon, dic).is_some() || !(rec || mon));
            assert!(mic_conflict("monitor", rec, mon, dic).is_some() || !(rec || dic));
        }
    }
}
