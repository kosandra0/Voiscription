//! Settings, system, providers, audio devices and dictation commands.
//! Every argument is validated here, not only in the UI.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::audio::capture::{self, CaptureConfig};
use crate::audio::denoise::{Cleaner, Noise, CLEAN_RATE};
use crate::audio::devices::{self, InputDevice};
use crate::audio::resample::{f32_to_pcm16_le, Resampler};
use crate::audio::wav::wav_bytes;
use crate::error::{AppError, AppResult};
use crate::events::{self, emit};
use crate::hotkeys::{self, ShortcutResult};
use crate::security::{self, SecretProvider};
use crate::state::AppState;
use crate::storage::provider_tests::{self, LiveRecord, ProviderTestRecord, StoredModel};
use crate::storage::settings::{self, AppSettings};
use crate::system::{self, SystemInfo};
use crate::transcription::http::ModelInfo;
use crate::transcription::live::LatencyMetrics;
use crate::transcription::local::{self, LocalStatus, SpeechDir};
use crate::transcription::{chatgpt, compat, enhancement, gemini, hosted, openai, qwen, registry};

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
    /// Windows reports an internet connection.
    pub online: bool,
    pub languages: Vec<TargetLanguage>,
}

/// A language the translator offers.
#[derive(Serialize)]
pub struct TargetLanguage {
    pub code: &'static str,
    pub name: &'static str,
    /// Written in Latin letters anyway.
    pub latin: bool,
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

fn system_autostart(on: bool) -> AppResult<()> {
    crate::system::set_autostart(on)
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
    if old.general.start_with_windows != new.general.start_with_windows {
        system_autostart(new.general.start_with_windows)?;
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
    if old.voice.shortcuts.cancel != new.voice.shortcuts.cancel && state.dictation.is_active() {
        hotkeys::set_cancel_shortcut(&app, false);
        hotkeys::set_cancel_shortcut(&app, true);
    }
    if (old.voice.widget_size, old.voice.widget_compact) != (new.voice.widget_size, new.voice.widget_compact) {
        crate::widget::resize(&app, &new.voice);
    }
    let low = compute_low_resource(&new);
    state.low_resource.store(low, std::sync::atomic::Ordering::Relaxed);
    let own = |s: &AppSettings| s.appearance.title_bar != "system";
    if own(&old) != own(&new) {
        crate::set_frame(&app, own(&new));
    }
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
        version: crate::APP_VERSION,
        data_dir: state.paths.data_dir.to_string_lossy().into(),
        default_recordings_dir: state.paths.default_recordings_dir.to_string_lossy().into(),
        log_dir: state.paths.log_dir.to_string_lossy().into(),
        low_resource_active: state.is_low_resource(),
        system: system::system_info(),
        online: crate::network::is_online(),
        languages: crate::language::TARGETS
            .iter()
            .map(|&(code, name, latin)| TargetLanguage { code, name, latin })
            .collect(),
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
    /// What live sessions with the current key have proved.
    pub live: Option<LiveRecord>,
}

#[tauri::command]
pub async fn provider_status(state: State<'_, AppState>) -> AppResult<Vec<ProviderStatus>> {
    let mut tests = provider_tests::load_all(&state.db)?;
    let mut live = provider_tests::load_live(&state.db)?;
    Ok(SecretProvider::all()
        .iter()
        .map(|p| {
            let has_key = security::has_key(*p);
            // A test result only describes a key that still exists.
            let last_test = if has_key { tests.remove(p.as_str()) } else { None };
            let live = if has_key { live.remove(p.as_str()) } else { None };
            ProviderStatus { provider: p.as_str(), has_key, last_test, live }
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
    if p == SecretProvider::Chatgpt {
        chatgpt::sign_out().await?;
    } else {
        security::delete_key(p)?;
    }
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
    store_settings(&app, &state, s)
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
        SecretProvider::Chatgpt => chatgpt::list_models().await,
        SecretProvider::Groq => compat::list_groq_models(&key).await,
        SecretProvider::Openrouter => compat::list_openrouter_models(&key).await,
        SecretProvider::Huggingface => hosted::list_hf_models(&key).await,
        SecretProvider::Cloudflare => hosted::list_cf_models(&key, &state.settings().ai.cloudflare_account).await,
        // No documented model list: this proves the key and region only.
        SecretProvider::Qwen => qwen::check_key(&key, &state.settings().ai.qwen_region).await.map(|()| Vec::new()),
    };
    let rec = match &result {
        Ok(models) => ProviderTestRecord::success(
            models
                .iter()
                .map(|m| StoredModel {
                    id: m.id.clone(),
                    uses: m.uses.iter().map(|u| u.to_string()).collect(),
                    free: m.free,
                })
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

pub(crate) fn open_in_browser(app: &AppHandle, url: &str) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    if system::open_unelevated(url) {
        return Ok(());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| AppError::Io(format!("could not open the browser: {e}")))
}

/// Opens OpenAI's sign-in page (through a short address on this PC) and waits for the answer. Then lists the models of the plan and picks one if none is set.
#[tauri::command]
pub async fn chatgpt_sign_in(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    chatgpt::sign_in(|url| open_in_browser(&app, url)).await?;
    provider_tests::clear(&state.db, chatgpt::ID)?;
    let test = test_provider(state.clone(), chatgpt::ID.into()).await?;
    let mut s = state.settings();
    let chosen = &mut s.ai.models.chatgpt_text;
    if !test.models.iter().any(|m| m.id == *chosen) {
        if let Some(first) = chatgpt::first_choice(&test.models) {
            *chosen = first.to_string();
            store_settings(&app, &state, s)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn cancel_chatgpt_sign_in() -> AppResult<()> {
    chatgpt::cancel_sign_in();
    Ok(())
}

/// The curated provider and model registry (static data, no network).
#[tauri::command]
pub async fn provider_registry() -> AppResult<&'static [registry::Provider]> {
    Ok(registry::PROVIDERS)
}

/// Opens an official provider page in the default browser. The UI names the page; it never passes an address.
#[tauri::command]
pub async fn open_provider_link(app: AppHandle, provider: String, link: String) -> AppResult<()> {
    let url = registry::provider(&provider)
        .and_then(|p| p.link(&link))
        .ok_or_else(|| AppError::NotFound("This provider has no such page.".into()))?;
    open_in_browser(&app, url)
}

/// Opens a page of the developer in the default browser. The UI names the page; it never passes an address.
#[tauri::command]
pub async fn open_about_link(app: AppHandle, link: String) -> AppResult<()> {
    let url = match link.as_str() {
        "github" => "https://github.com/kosandra0",
        "source" => "https://github.com/kosandra0/Voiscription",
        "privacy" => "https://kosandra0.github.io/Voiscription/privacy",
        "android" => "https://kosandra0.github.io/Voiscription/#standard",
        "android-direct" => "https://kosandra0.github.io/Voiscription/#direct",
        "instagram" => "https://www.instagram.com/i.have.lost.it.all/",
        "telegram" => "https://t.me/i_am_the_last_passenger",
        _ => return Err(AppError::NotFound("There is no such page.".into())),
    };
    open_in_browser(&app, url)
}

/// Opens a live session up to the provider's confirmation and closes it. Sends no audio.
#[tauri::command]
pub async fn test_live_session(app: AppHandle, provider: String) -> AppResult<()> {
    crate::transcription::live::test_session(&app, &provider).await.map(|_| ())
}

/// Plain-text facts about the last live session. No key, audio, transcript text or file path.
#[tauri::command]
pub async fn live_diagnostics_report(state: State<'_, AppState>) -> AppResult<Option<String>> {
    Ok(state.dictation.diagnostics().map(|d| d.report(crate::APP_VERSION, &system::windows_version())))
}

/// Restarts Voiscrption with administrator rights after the Windows question was accepted.
#[tauri::command]
pub async fn restart_as_admin(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let recording = state.recording.lock().map(|r| r.is_some()).unwrap_or(false);
    if recording || state.dictation.is_running() || state.jobs.has_active() {
        return Err(AppError::Busy("Finish the current recording, voice typing or transcription first".into()));
    }
    if system::is_elevated() {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(system::relaunch_elevated)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))??;
    tracing::info!("restarting as administrator");
    crate::shutdown(&app).await;
    Ok(())
}

// ---------- local speech engine ----------

fn speech_dir(state: &AppState) -> SpeechDir {
    SpeechDir(state.paths.speech_dir.clone())
}

#[tauri::command]
pub async fn local_status(state: State<'_, AppState>) -> AppResult<LocalStatus> {
    Ok(local::status(&speech_dir(&state)))
}

/// Downloads one model (and the engine the first time). The UI asks for confirmation before calling this.
#[tauri::command]
pub async fn install_local_model(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    local::install(&speech_dir(&state), &id, &|p| emit(&app, events::LOCAL_INSTALL, p.clone())).await?;
    // The first model becomes the selected one, and is used where no provider is chosen yet. A chosen provider stays.
    let before = state.settings();
    let mut s = before.clone();
    if s.ai.local_model.is_empty() || !speech_dir(&state).model_installed(&s.ai.local_model) {
        s.ai.local_model = id;
    }
    s.ai.fill_unset_with_local();
    if s != before {
        store_settings(&app, &state, s)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn cancel_local_install() -> AppResult<()> {
    local::cancel_install();
    Ok(())
}

#[tauri::command]
pub async fn remove_local_model(app: AppHandle, state: State<'_, AppState>, id: String) -> AppResult<()> {
    let dir = speech_dir(&state);
    let (d, i) = (dir.clone(), id.clone());
    tauri::async_runtime::spawn_blocking(move || local::remove(&d, &i))
        .await
        .map_err(|_| AppError::Internal("removing the model crashed".into()))??;
    let mut s = state.settings();
    if s.ai.local_model == id {
        // Move to another installed model, or stop using the local engine.
        match local::MODELS.iter().find(|m| dir.model_installed(m.id)) {
            Some(m) => s.ai.local_model = m.id.into(),
            None => {
                s.ai.local_model.clear();
                for p in [&mut s.ai.live_provider, &mut s.ai.file_provider] {
                    if p == "local" {
                        p.clear();
                    }
                }
            }
        }
        store_settings(&app, &state, s)?;
    }
    Ok(())
}

fn store_settings(app: &AppHandle, state: &AppState, s: AppSettings) -> AppResult<()> {
    settings::save(&state.db, &s)?;
    *state.settings.write().map_err(|_| AppError::Internal("settings lock".into()))? = s.clone();
    emit(app, "settings-changed", s);
    Ok(())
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
    let side = s.audio.side();
    let level_app = app.clone();
    let handle = tauri::async_runtime::spawn_blocking(move || {
        capture::start(CaptureConfig {
            device_id: device_id.or(s.audio.input_device_id),
            auto_fallback: s.audio.auto_fallback,
            side,
            wav_path: None,
            stream: None,
            level_interval_ms: 60,
            on_level: Some(Box::new(move |rms, peak| {
                events::emit_visible(
                    &level_app,
                    events::AUDIO_LEVEL,
                    events::LevelPayload { source: "monitor", rms, peak },
                );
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

/// One take of the microphone as it is and with both kinds of noise cancellation: base64 WAV files.
#[derive(Serialize)]
pub struct NoisePreview {
    off: String,
    noise: String,
    voice: String,
}

const PREVIEW_SECS: u64 = 8;

/// Records a few seconds for the noise cancellation preview. Nothing stays on disk.
#[tauri::command]
pub async fn preview_noise(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> AppResult<NoisePreview> {
    state.ensure_mic_free("monitor")?;
    state.stop_monitor();
    let s = state.settings();
    let path = std::env::temp_dir().join(format!("voiscrption-preview-{}.wav", uuid::Uuid::new_v4()));
    let (file, level_app) = (path.clone(), app.clone());
    let handle = tauri::async_runtime::spawn_blocking(move || {
        capture::start(CaptureConfig {
            device_id: device_id.or(s.audio.input_device_id.clone()),
            auto_fallback: s.audio.auto_fallback,
            side: s.audio.side(),
            wav_path: Some(file),
            stream: None,
            level_interval_ms: 60,
            on_level: Some(Box::new(move |rms, peak| {
                events::emit_visible(
                    &level_app,
                    events::AUDIO_LEVEL,
                    events::LevelPayload { source: "monitor", rms, peak },
                );
            })),
            on_error: None,
        })
    })
    .await
    .map_err(|_| AppError::Internal("audio start crashed".into()))??;
    *state.monitor.lock().map_err(|_| AppError::Internal("state lock".into()))? = Some(handle);
    tokio::time::sleep(std::time::Duration::from_secs(PREVIEW_SECS)).await;
    // Gone if the page was left in the meantime.
    let handle = state.monitor.lock().ok().and_then(|mut m| m.take());
    tauri::async_runtime::spawn_blocking(move || {
        let made = match handle {
            Some(h) => {
                let outcome = h.stop();
                match outcome.error {
                    Some(e) => Err(AppError::Audio(e)),
                    None => versions(&path),
                }
            }
            None => Err(AppError::Audio("The preview was stopped.".into())),
        };
        let _ = std::fs::remove_file(&path);
        made
    })
    .await
    .map_err(|_| AppError::Internal("preview crashed".into()))?
}

fn versions(path: &std::path::Path) -> AppResult<NoisePreview> {
    let unreadable = |e: hound::Error| AppError::Audio(format!("could not read the preview: {e}"));
    let mut reader = hound::WavReader::open(path).map_err(unreadable)?;
    let rate = reader.spec().sample_rate;
    let samples = reader
        .samples::<i16>()
        .map(|s| s.map(|v| f32::from(v) / 32_767.0))
        .collect::<Result<Vec<f32>, _>>()
        .map_err(unreadable)?;
    let version = |mode| STANDARD.encode(wav_16k(&samples, rate, mode));
    Ok(NoisePreview { off: version(Noise::Off), noise: version(Noise::Noise), voice: version(Noise::Voice) })
}

/// The sound as the AI provider gets it (16 kHz), in a WAV file.
fn wav_16k(samples: &[f32], rate: u32, mode: Noise) -> Vec<u8> {
    let (sound, rate) = match Cleaner::new(rate, mode) {
        Some(mut cleaner) => {
            let mut out = Vec::new();
            cleaner.process(samples, &mut out);
            cleaner.flush(&mut out);
            (out, CLEAN_RATE)
        }
        None => (samples.to_vec(), rate),
    };
    let mut resampler = Resampler::new(rate, 16_000);
    let mut small = Vec::new();
    resampler.process(&sound, &mut small);
    resampler.flush(&mut small);
    let mut pcm = Vec::with_capacity(small.len() * 2);
    f32_to_pcm16_le(&small, &mut pcm);
    wav_bytes(&pcm, 16_000)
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

/// Pauses or goes on with voice typing. The session stays; nothing is heard meanwhile.
#[tauri::command]
pub async fn pause_dictation(app: AppHandle, paused: bool) -> AppResult<()> {
    crate::transcription::live::pause(&app, paused)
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
    let app2 = app.clone();
    app.run_on_main_thread(move || crate::show_main(&app2)).map_err(|e| AppError::Internal(e.to_string()))
}
