//! Settings, system, providers, audio devices and dictation commands.
//! Every argument is validated here, not only in the UI.

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::audio::capture::{self, CaptureConfig};
use crate::audio::devices::{self, InputDevice};
use crate::error::{AppError, AppResult};
use crate::events::{self, emit};
use crate::hotkeys::{self, ShortcutResult};
use crate::security::{self, SecretProvider};
use crate::state::AppState;
use crate::storage::provider_tests::{self, ProviderTestRecord, StoredModel};
use crate::storage::settings::{self, AppSettings};
use crate::system::{self, SystemInfo};
use crate::transcription::http::ModelInfo;
use crate::transcription::live::LatencyMetrics;
use crate::transcription::{enhancement, gemini, openai};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSettingsResult {
    pub settings: AppSettings,
    pub shortcuts: Vec<ShortcutResult>,
    pub low_resource_active: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: &'static str,
    pub data_dir: String,
    pub default_recordings_dir: String,
    pub log_dir: String,
    pub low_resource_active: bool,
    pub system: SystemInfo,
}

pub fn compute_low_resource(s: &AppSettings) -> bool {
    match s.performance.low_resource.as_str() {
        "on" => true,
        "off" => false,
        _ => system::system_info().low_resource_recommended,
    }
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    Ok(state.settings())
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> AppResult<SaveSettingsResult> {
    let new = settings.sanitized();
    let old = state.settings();
    if let Some(dir) = new.recording.folder.as_deref().filter(|d| !d.trim().is_empty()) {
        let p = std::path::Path::new(dir);
        if !p.is_absolute() {
            return Err(AppError::Validation("The recordings folder must be a full path.".into()));
        }
        std::fs::create_dir_all(p).map_err(|e| AppError::Io(format!("cannot use that recordings folder: {e}")))?;
        let _ = app.asset_protocol_scope().allow_directory(p, false);
    }
    settings::save(&state.db, &new)?;
    *state.settings.write().map_err(|_| AppError::Internal("settings lock".into()))? = new.clone();
    let shortcuts = if old.voice.shortcuts != new.voice.shortcuts
        || old.voice.push_to_talk_enabled != new.voice.push_to_talk_enabled
    {
        hotkeys::apply(&app, &new.voice.shortcuts, new.voice.push_to_talk_enabled)
    } else {
        Vec::new()
    };
    let low = compute_low_resource(&new);
    state.low_resource.store(low, std::sync::atomic::Ordering::Relaxed);
    emit(&app, "settings-changed", new.clone());
    Ok(SaveSettingsResult { settings: new, shortcuts, low_resource_active: low })
}

#[tauri::command]
pub async fn register_shortcuts(app: AppHandle, state: State<'_, AppState>) -> AppResult<Vec<ShortcutResult>> {
    let s = state.settings();
    Ok(hotkeys::apply(&app, &s.voice.shortcuts, s.voice.push_to_talk_enabled))
}

/// Pauses the global shortcuts while a new combination is being recorded; `register_shortcuts` resumes them.
#[tauri::command]
pub async fn suspend_shortcuts(app: AppHandle) -> AppResult<()> {
    hotkeys::suspend(&app);
    Ok(())
}

#[tauri::command]
pub async fn app_info(state: State<'_, AppState>) -> AppResult<AppInfo> {
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        data_dir: state.paths.data_dir.to_string_lossy().into(),
        default_recordings_dir: state.paths.default_recordings_dir.to_string_lossy().into(),
        log_dir: state.paths.log_dir.to_string_lossy().into(),
        low_resource_active: state.is_low_resource(),
        system: system::system_info(),
    })
}

// ---------- providers ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider: &'static str,
    /// Only a presence flag. The key itself never leaves Rust.
    pub has_key: bool,
    /// Result of the last connection test with the current key; None = not tested.
    pub last_test: Option<ProviderTestRecord>,
}

#[tauri::command]
pub async fn provider_status(state: State<'_, AppState>) -> AppResult<Vec<ProviderStatus>> {
    let mut tests = provider_tests::load_all(&state.db)?;
    Ok(SecretProvider::all()
        .iter()
        .map(|p| {
            let has_key = security::has_key(*p);
            // A test result only describes a key that still exists.
            let last_test = if has_key { tests.remove(p.as_str()) } else { None };
            ProviderStatus { provider: p.as_str(), has_key, last_test }
        })
        .collect())
}

#[tauri::command]
pub async fn save_api_key(state: State<'_, AppState>, provider: String, key: String) -> AppResult<()> {
    let p = SecretProvider::parse(&provider)?;
    security::store_key(p, &key)?;
    // A new key has not been tested yet.
    provider_tests::clear(&state.db, p.as_str())
}

#[tauri::command]
pub async fn remove_api_key(app: AppHandle, state: State<'_, AppState>, provider: String) -> AppResult<()> {
    let p = SecretProvider::parse(&provider)?;
    security::delete_key(p)?;
    provider_tests::clear(&state.db, p.as_str())?;
    // Clear selections that depended on this key so nothing points at a missing credential.
    let mut s = state.settings();
    let name = p.as_str();
    if s.ai.live_provider == name {
        s.ai.live_provider.clear();
    }
    if s.ai.file_provider == name {
        s.ai.file_provider.clear();
    }
    if s.ai.enhance_provider == name {
        s.ai.enhance_provider.clear();
    }
    settings::save(&state.db, &s)?;
    *state.settings.write().map_err(|_| AppError::Internal("settings lock".into()))? = s.clone();
    emit(&app, "settings-changed", s);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTest {
    pub provider: String,
    pub ok: bool,
    pub models: Vec<ModelInfo>,
}

/// Minimal authenticated request (model list). Never uploads audio.
#[tauri::command]
pub async fn test_provider(state: State<'_, AppState>, provider: String) -> AppResult<ProviderTest> {
    let p = SecretProvider::parse(&provider)?;
    let key = security::require_key(p)?;
    let result = match p {
        SecretProvider::Openai => openai::list_models(&key).await,
        SecretProvider::Gemini => gemini::list_models(&key).await,
        SecretProvider::Anthropic => enhancement::list_claude_models(&key).await,
    };
    let rec = match &result {
        Ok(models) => ProviderTestRecord::success(
            models
                .iter()
                .map(|m| StoredModel { id: m.id.clone(), uses: m.uses.iter().map(|u| u.to_string()).collect() })
                .collect(),
        ),
        // AppError messages are user-facing and already scrubbed of secrets.
        Err(e) => ProviderTestRecord::failure(e.to_string()),
    };
    if let Err(e) = provider_tests::record(&state.db, p.as_str(), rec) {
        tracing::warn!("could not store the provider test result: {e}");
    }
    Ok(ProviderTest { provider, ok: true, models: result? })
}

// ---------- audio devices / mic test ----------

#[tauri::command]
pub async fn list_input_devices() -> AppResult<Vec<InputDevice>> {
    tauri::async_runtime::spawn_blocking(devices::list_input_devices)
        .await
        .map_err(|_| AppError::Internal("device enumeration crashed".into()))?
}

#[tauri::command]
pub async fn start_mic_test(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> AppResult<String> {
    state.ensure_mic_free("monitor")?;
    state.stop_monitor();
    let s = state.settings();
    let level_app = app.clone();
    let handle = tauri::async_runtime::spawn_blocking(move || {
        capture::start(CaptureConfig {
            device_id: device_id.or(s.audio.input_device_id),
            auto_fallback: s.audio.auto_fallback,
            wav_path: None,
            stream: None,
            level_interval_ms: 60,
            on_level: Some(Box::new(move |rms, peak| {
                emit(&level_app, events::AUDIO_LEVEL, events::LevelPayload { source: "monitor", rms, peak });
            })),
            on_error: None,
        })
    })
    .await
    .map_err(|_| AppError::Internal("audio start crashed".into()))??;
    let name = handle.info.device_name.clone();
    *state.monitor.lock().map_err(|_| AppError::Internal("state lock".into()))? = Some(handle);
    Ok(name)
}

#[tauri::command]
pub async fn stop_mic_test(state: State<'_, AppState>) -> AppResult<()> {
    state.stop_monitor();
    Ok(())
}

// ---------- dictation ----------

#[tauri::command]
pub async fn start_dictation(app: AppHandle) -> AppResult<String> {
    crate::transcription::live::start(&app, "app")
}

#[tauri::command]
pub async fn stop_dictation(app: AppHandle) -> AppResult<()> {
    crate::transcription::live::stop(&app).await
}

#[tauri::command]
pub async fn cancel_dictation(app: AppHandle) -> AppResult<()> {
    crate::transcription::live::cancel(&app).await
}

#[tauri::command]
pub async fn dictation_active(state: State<'_, AppState>) -> AppResult<bool> {
    Ok(state.dictation.is_active())
}

/// Current dictation state and visible text, for windows that open mid-session.
#[tauri::command]
pub async fn dictation_snapshot(
    state: State<'_, AppState>,
) -> AppResult<crate::transcription::live::DictationSnapshot> {
    Ok(state.dictation.snapshot())
}

#[tauri::command]
pub async fn dictation_metrics(state: State<'_, AppState>) -> AppResult<Vec<LatencyMetrics>> {
    Ok(state.dictation.recent_metrics())
}

#[tauri::command]
pub async fn set_widget_visible(app: AppHandle, visible: bool) -> AppResult<()> {
    if visible {
        crate::widget::show(&app);
    } else {
        crate::widget::hide(&app);
    }
    Ok(())
}

#[tauri::command]
pub async fn copy_text(app: AppHandle, text: String) -> AppResult<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    app.clipboard().write_text(text).map_err(|e| AppError::Internal(format!("clipboard: {e}")))
}

#[tauri::command]
pub async fn quit_app(app: AppHandle) -> AppResult<()> {
    crate::shutdown(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn show_main_window(app: AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    Ok(())
}
