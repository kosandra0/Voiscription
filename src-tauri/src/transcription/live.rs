//! System-wide dictation: microphone -> live provider WebSocket -> partial/final text ->
//! insertion into the text box that has focus (or only into the window where dictation started).
//!
//! Guarantees:
//! * Capture starts immediately; audio is queued (bounded) while the socket connects. Nothing is sent before the
//!   provider confirms the session, and the state stays "connecting" until then.
//! * Partial text is shown in the app/widget and not inserted while it may still change. When the provider is late with the
//!   final text after a pause, or the session ends, the last unconfirmed words count as they are.
//! * Each final utterance is inserted at most once, in commit order (live insertion mode).
//! * Cancel ends the session at once and types what was recognised so far (or, if the user chose so, nothing more). A connection that breaks is replaced: audio whose text had not arrived is sent
//!   again, so no words are lost. Only repeated failures end the session, visibly.
//! * Every confirmed word is saved to the library (if enabled), also after a cancel or an error.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::early;
use super::gemini::GeminiLive;
use super::guard;
use super::hearing::{self, Ear, Hearing};
use super::local::{self, LocalLive};
use super::openai::OpenAiLive;
use super::protocol::{LiveEvent, LiveProtocol};
use super::qwen::QwenLive;
use super::session::{self, Incoming, LiveDiagnostics, LiveStage, Timeouts};
use super::smart::{continues, Formatter, Style, TextModel, Work};
use super::types::{split_languages, ProviderError, ProviderErrorKind, TranscriptionOptions};
use crate::audio::capture::{self, AudioMsg, CaptureConfig, CaptureHandle, StreamTarget};
use crate::audio::denoise::Noise;
use crate::audio::vad::Vad;
use crate::error::{AppError, AppResult};
use crate::events::{self, emit, notice};
use crate::insertion::{self, Destination, Focus, Goes, InsertOutcome, Stamp, WindowTarget};
use crate::security::{self, SecretProvider};
use crate::state::AppState;
use crate::storage::learned::{self, Learned};
use crate::storage::provider_tests;
use crate::storage::settings::AppSettings;
use crate::storage::transcripts::{self, NewSegment, NewTranscript};
use crate::storage::usage;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct LatencyMetrics {
    pub session_id: String,
    pub provider: String,
    pub model: String,
    /// Milliseconds after the hotkey/start request.
    pub capture_started_ms: Option<u64>,
    pub socket_ready_ms: Option<u64>,
    pub first_audio_sent_ms: Option<u64>,
    pub first_partial_ms: Option<u64>,
    pub first_final_ms: Option<u64>,
    pub completed_ms: Option<u64>,
    pub dropped_audio_chunks: u64,
    pub utterances: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DictationStatePayload {
    pub session_id: String,
    /// "connecting" | "listening" | "finishing" | "idle" | "error" | "cancelled"
    pub state: &'static str,
    /// How far the session got, e.g. "awaitingSetupComplete" while connecting.
    pub stage: LiveStage,
    /// How far on-device recognition is behind the speaker, when a second or more.
    pub lag_ms: Option<u64>,
    pub provider: String,
    pub mode: String,
    pub text: Option<String>,
    pub error: Option<String>,
    pub device: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TextPayload<'a> {
    session_id: &'a str,
    item_id: &'a str,
    text: &'a str,
    /// The text continues the sentence before it, whose full stop goes.
    goes_on: bool,
}

enum Control {
    Cancel,
}

struct Active {
    capture: Option<CaptureHandle>,
    control: mpsc::Sender<Control>,
}

#[derive(Default)]
pub struct DictationController {
    active: Mutex<Option<Active>>,
    busy: AtomicBool,
    /// Sessions whose task has not ended yet (text may still be on its way to the library).
    running: AtomicU32,
    last_metrics: Mutex<Vec<LatencyMetrics>>,
    /// Latest state and the visible tail of the text, so a window opened mid-session (e.g. the
    /// lazily created widget) can show the current state instead of waiting for the next event.
    snapshot: Mutex<DictationSnapshot>,
    /// Secret-free facts about the last live session or session test, for "Copy diagnostics".
    last_diagnostics: Mutex<Option<LiveDiagnostics>>,
    /// When words last arrived (or the session became ready), for the automatic stop.
    last_words: Mutex<Option<Instant>>,
    /// The current session was stopped because nobody spoke.
    idle_stopped: AtomicBool,
}

/// Maximum characters of finalized text kept for the snapshot (display only).
const SNAPSHOT_TAIL_CHARS: usize = 400;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct DictationSnapshot {
    pub state: Option<DictationStatePayload>,
    pub final_text: String,
    pub partial: String,
    /// Unix time in ms when the current/last session started listening (for elapsed-time displays).
    pub started_at_ms: Option<u64>,
    /// The user paused it: the microphone is not listened to.
    pub paused: bool,
}

impl DictationSnapshot {
    /// Applies a state change. The first state of a new session clears the text of the previous one. The elapsed
    /// time starts when the session is ready, not while it connects.
    pub fn apply_state(&mut self, p: &DictationStatePayload) {
        if p.state == "connecting" && self.state.as_ref().map(|s| &s.session_id) != Some(&p.session_id) {
            self.final_text.clear();
            self.partial.clear();
            self.started_at_ms = None;
            self.paused = false;
        }
        if p.state == "listening" && self.started_at_ms.is_none() {
            self.started_at_ms =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as u64);
        }
        if matches!(p.state, "idle" | "error" | "cancelled") {
            self.partial.clear();
        }
        self.state = Some(p.clone());
    }

    pub fn apply_partial(&mut self, text: &str) {
        self.partial = text.to_string();
    }

    /// Appends finalized text and keeps only the last `SNAPSHOT_TAIL_CHARS` characters.
    pub fn apply_final(&mut self, text: &str, goes_on: bool) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if goes_on {
            reopen(&mut self.final_text);
        }
        let piece = insertion::join_piece(self.final_text.chars().last(), text);
        self.final_text.push_str(&piece);
        let n = self.final_text.chars().count();
        if n > SNAPSHOT_TAIL_CHARS {
            self.final_text = self.final_text.chars().skip(n - SNAPSHOT_TAIL_CHARS).collect();
        }
        self.partial.clear();
    }
}

/// Takes the full stop off the end of a text whose last sentence goes on. False when it does not end with one.
fn reopen(text: &mut String) -> bool {
    let ends = text.ends_with(['.', '।', '۔', '。']) && !text.ends_with("..");
    if ends {
        text.pop();
    }
    ends
}

impl DictationController {
    pub fn snapshot(&self) -> DictationSnapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn update_snapshot(&self, f: impl FnOnce(&mut DictationSnapshot)) {
        if let Ok(mut s) = self.snapshot.lock() {
            f(&mut s);
        }
    }

    fn words_arrived(&self) {
        if let Ok(mut t) = self.last_words.lock() {
            *t = Some(Instant::now());
        }
    }

    pub fn diagnostics(&self) -> Option<LiveDiagnostics> {
        self.last_diagnostics.lock().ok().and_then(|d| d.clone())
    }

    pub fn is_active(&self) -> bool {
        self.active.lock().map(|a| a.is_some()).unwrap_or(false)
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst) > 0
    }

    pub fn recent_metrics(&self) -> Vec<LatencyMetrics> {
        self.last_metrics.lock().map(|m| m.clone()).unwrap_or_default()
    }

    fn push_metrics(&self, m: LatencyMetrics) {
        if let Ok(mut v) = self.last_metrics.lock() {
            v.push(m);
            let n = v.len();
            if n > 20 {
                v.drain(..n - 20);
            }
        }
    }
}

/// Start origin of the hold-to-talk shortcut.
pub const PUSH_TO_TALK: &str = "push-to-talk";

/// Audio held while a session connects or reconnects (40 s of 100 ms frames), so no speech is lost.
const AUDIO_QUEUE_FRAMES: usize = 400;

enum Engine {
    Cloud(Box<dyn LiveProtocol>),
    Local(LocalLive),
}

struct SessionCtx {
    session_id: String,
    provider: String,
    model: String,
    mode: String,
    target: Option<WindowTarget>,
    target_policy: String,
    clipboard_fallback: bool,
    save_history: bool,
    /// Hold to talk: the shortcut keys are down while speaking, so text is typed after they are released.
    hold: bool,
    started: Instant,
    device: String,
    /// How the words are written. Follows the settings while the session runs.
    writing: Mutex<Writing>,
    /// The languages named in the settings, then those the user usually speaks.
    expected: Vec<String>,
    /// Stop after this long without words.
    idle: Option<Duration>,
    learn: bool,
    /// Cancelling still types the words recognised so far.
    cancel_types: bool,
}

/// How the recognised words are written: corrected, translated, in which letters.
#[derive(Clone)]
struct Writing {
    style: Arc<Style>,
    smart: Option<Arc<Formatter>>,
    /// The settings it was made from.
    from: WritingSettings,
}

#[derive(Clone, PartialEq)]
struct WritingSettings {
    smart_format: bool,
    correction: String,
    translate_to: String,
    script: String,
    listen_again: bool,
    careful: bool,
    enhancement: bool,
    writer: String,
    /// The model of the writer.
    model: String,
}

impl WritingSettings {
    fn of(s: &AppSettings) -> Self {
        WritingSettings {
            smart_format: s.voice.smart_format,
            correction: s.voice.correction.clone(),
            translate_to: s.voice.translate_to.clone(),
            script: s.voice.script.clone(),
            listen_again: s.voice.listen_again,
            careful: s.voice.careful,
            enhancement: s.ai.enhancement_enabled,
            writer: s.voice.writer.clone(),
            model: s.ai.model_for(&s.voice.writer, "text").to_string(),
        }
    }
}

/// Prepares the text step from the settings. `key` is the provider's key; it is not needed for local models.
fn writing(app: &AppHandle, settings: &AppSettings, provider: &str, key: &str) -> AppResult<Writing> {
    let state = app.state::<AppState>();
    let lessons = learned::load(&state.db).unwrap_or_else(|e| {
        tracing::warn!("could not read what was learned: {e}");
        Learned::default()
    });
    let v = &settings.voice;
    let style = Style::new(
        (v.smart_format && settings.ai.enhancement_enabled).then_some(v.correction.as_str()),
        &v.translate_to,
        &v.script,
        lessons,
        &split_languages(&v.language),
        &v.vocabulary,
    );
    // Words in the wrong language must not be typed into somebody's chat: say what is missing instead.
    let writer = if v.writer.is_empty() { provider } else { v.writer.as_str() };
    if style.translate.is_some() && (writer == "local" || !settings.ai.enhancement_enabled) {
        return Err(AppError::Validation(
            if writer == "local" {
                "Offline models cannot translate. On the Voice Typing page, choose who corrects and translates (for \
                 example your ChatGPT plan), or set the translation to \"Do not translate\"."
            } else {
                "Translation needs \"Enable AI text enhancement\" under AI Providers. Turn it on, or set the translation \
                 to \"Do not translate\"."
            }
            .into(),
        ));
    }
    let mut smart = None;
    if writer != "local" && style.wanted() && settings.ai.enhancement_enabled {
        let model = |p: &str, key: &str| TextModel::new(p, key, settings.ai.model_for(p, "text"), settings.ai.place(p));
        let own = model(provider, key).map(|m| m.carefully(v.careful));
        let chosen = if writer == provider {
            own
        } else {
            match security::read_key(SecretProvider::parse(writer)?)? {
                Some(key) => model(writer, &key).map(|m| m.with_help(own)),
                None => {
                    let name = super::types::display_name(writer);
                    let message = format!(
                        "{name} is chosen for correcting and translating, but it is not connected. Connect it under AI \
                         Providers, or choose another one on the Voice Typing page."
                    );
                    if style.translate.is_some() {
                        return Err(AppError::Validation(message));
                    }
                    notice(app, "warning", message);
                    own
                }
            }
        };
        // The sound stays with the provider that transcribes it. If somebody else writes, it only listens again.
        let ear = (v.listen_again && provider == "gemini" && !key.is_empty())
            .then(|| Ear::new(key, &style.speaks, &style.learned.hints(&style.vocabulary), &style.vocabulary));
        let listen = v.listen_again && writer == provider;
        smart = chosen.map(|m| Arc::new(Formatter::new(app, m, style.clone(), listen, ear)));
        if smart.is_none() && style.translate.is_some() {
            return Err(AppError::Validation(format!(
                "To translate with {}, choose its text model under AI Providers > Text enhancement first.",
                super::types::display_name(writer)
            )));
        }
    }
    Ok(Writing { style: Arc::new(style), smart, from: WritingSettings::of(settings) })
}

impl SessionCtx {
    fn writing(&self) -> Writing {
        self.writing.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The text step for the next phrase. A change in the settings counts at once, without a new session.
    fn current_writing(&self, app: &AppHandle) -> Writing {
        let now = app.state::<AppState>().settings();
        let mut held = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let wanted = WritingSettings::of(&now);
        if held.from != wanted {
            let key = match SecretProvider::parse(&self.provider) {
                Ok(p) => security::require_key(p).unwrap_or_default(),
                Err(_) => String::new(),
            };
            match writing(app, &now, &self.provider, &key) {
                Ok(w) => {
                    tracing::info!("voice typing: new text settings applied while listening");
                    *held = w;
                }
                Err(e) => {
                    // Said once; the session goes on as before.
                    held.from = wanted;
                    notice(app, "warning", e.to_string());
                }
            }
        }
        held.clone()
    }
}

/// Records the state in the snapshot, then emits it to all windows.
fn emit_state(app: &AppHandle, p: DictationStatePayload) {
    app.state::<AppState>().dictation.update_snapshot(|s| s.apply_state(&p));
    crate::phone::dictation_state(p.state);
    if let (true, "error", Some(why)) = (cfg!(target_os = "android"), p.state, p.error.as_deref()) {
        // The dot and the keyboard are used over other apps, where Voiscription's own window cannot say what is wrong.
        crate::phone::toast(why);
    }
    emit(app, events::DICTATION_STATE, p);
}

/// Starts dictation. Fails fast with a setup message when no provider/key is configured.
pub fn start(app: &AppHandle, origin: &str) -> AppResult<String> {
    let state = app.state::<AppState>();
    let ctl = &state.dictation;
    if ctl.busy.swap(true, Ordering::SeqCst) {
        return Err(AppError::Busy("Voice typing is already starting".into()));
    }
    let result = start_inner(app, &state, origin);
    ctl.busy.store(false, Ordering::SeqCst);
    if let Err(e) = &result {
        // Report through the dictation state so both the main window and the widget show it.
        let s = state.settings();
        emit_state(
            app,
            DictationStatePayload {
                session_id: String::new(),
                state: "error",
                stage: LiveStage::Failed,
                lag_ms: None,
                provider: s.ai.live_provider.clone(),
                mode: s.voice.insertion_mode.clone(),
                text: None,
                error: Some(e.to_string()),
                device: None,
            },
        );
        // Started from a hotkey or the tray: the main window may be hidden, so show the widget.
        if origin != "app" {
            crate::widget::show(app);
        }
    }
    result
}

fn start_inner(app: &AppHandle, state: &AppState, origin: &str) -> AppResult<String> {
    if state.dictation.is_active() {
        return Err(AppError::Busy("Voice typing is already active".into()));
    }
    state.stop_monitor();
    state.ensure_mic_free("dictation")?;
    let t0 = Instant::now();
    // Capture the target before any of our windows can change focus.
    let target = insertion::foreground();
    let mut settings = state.settings();
    let provider = settings.ai.live_provider.clone();
    if provider.is_empty() {
        return Err(AppError::Validation(
            "Choose how to transcribe under AI Providers first: the local engine (no key) or a cloud provider.".into(),
        ));
    }
    // Windows hides the keyboard from normal apps while an administrator window is in front, so the release of the
    // keys would be reported at once and nothing would be recorded.
    if origin == PUSH_TO_TALK && target.is_some_and(insertion::blocked_by_elevation) {
        return Err(AppError::Validation(
            "Hold to talk does not work while an administrator app is in front. Use the start/stop shortcut, or turn on \
             \"Type into administrator apps\" in Settings."
                .into(),
        ));
    }
    // At once, instead of after several attempts to connect.
    if provider != "local" && crate::network::now() == crate::network::Connection::Disconnected {
        return Err(AppError::Validation(format!(
            "There is no internet connection, so {} cannot work. Connect to the internet, or choose an offline speech \
             model under \"Transcribe with\".",
            super::types::display_name(&provider)
        )));
    }
    let key = match provider.as_str() {
        "local" => String::new(),
        p => security::require_key(SecretProvider::parse(p)?)?,
    };
    let writing = writing(app, &settings, &provider, &key)?;
    let mut expected = split_languages(&settings.voice.language);
    expected.extend(writing.style.learned.usual_languages());
    settings.voice.vocabulary = writing.style.learned.vocabulary(&settings.voice.vocabulary);
    let engine = if provider == "local" {
        let model_id = settings.ai.local_model.clone();
        let dir = local::SpeechDir(state.paths.speech_dir.clone());
        if !dir.ready(&model_id) {
            return Err(AppError::Validation(
                "Download a local speech model under AI Providers > Local models first, or choose a cloud provider."
                    .into(),
            ));
        }
        Engine::Local(LocalLive { dir, model_id })
    } else {
        Engine::Cloud(build_protocol(&settings, &provider, key)?)
    };
    let (rate, frame_ms, model) = match &engine {
        Engine::Cloud(p) => (p.sample_rate(), p.frame_ms(), p.model().to_string()),
        Engine::Local(l) => (local::RATE, 100, l.model_id.clone()),
    };
    let vad = match &engine {
        Engine::Cloud(p) if p.client_commits() => Some(Vad::new(rate)),
        Engine::Cloud(p) if !p.pause_messages().is_empty() => Some(Vad::pauses(rate)),
        _ => None,
    };
    let session_id = uuid::Uuid::new_v4().to_string();
    // Show the new session before the microphone opens, which can take a second or more.
    let connecting = |device: Option<String>| DictationStatePayload {
        session_id: session_id.clone(),
        state: "connecting",
        stage: LiveStage::Connecting,
        lag_ms: None,
        provider: provider.clone(),
        mode: settings.voice.insertion_mode.clone(),
        text: None,
        error: None,
        device,
    };
    let (audio_tx, audio_rx) = mpsc::channel::<AudioMsg>(AUDIO_QUEUE_FRAMES);
    let (control_tx, control_rx) = mpsc::channel::<Control>(4);

    let level_app = app.clone();
    let err_app = app.clone();
    let interval = if state.is_low_resource() { 120 } else { 60 };
    let wanted = CaptureConfig {
        device_id: settings.audio.input_device_id.clone(),
        auto_fallback: settings.audio.auto_fallback,
        side: settings.audio.side(),
        wav_path: None,
        stream: Some(StreamTarget { rate, frame_ms, tx: audio_tx, vad, noise: Noise::parse(&settings.audio.noise) }),
        level_interval_ms: interval,
        on_level: Some(Box::new(move |rms, peak| {
            crate::phone::dictation_level(rms);
            events::emit_visible(
                &level_app,
                events::AUDIO_LEVEL,
                events::LevelPayload { source: "dictation", rms, peak },
            );
        })),
        on_error: Some(std::sync::Arc::new(move |msg: String| {
            tracing::warn!("microphone error during dictation: {msg}");
            notice(&err_app, "error", "The microphone stopped working. Voice typing was stopped; text so far is kept.");
            let app2 = err_app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = stop(&app2).await;
            });
        })),
    };
    // The microphone opens while the widget is drawn, so that the first words are not lost.
    let opening = std::thread::spawn(move || (capture::start(wanted), t0.elapsed()));
    emit_state(app, connecting(None));
    if settings.voice.widget_enabled {
        crate::widget::show(app);
    }
    let (capture, opened_after) =
        opening.join().map_err(|_| AppError::Audio("The microphone could not be opened. Try again.".into()))?;
    let capture = capture?;
    if capture.info.fell_back_to_default {
        notice(
            app,
            "warning",
            format!("Selected microphone unavailable; using the default device ({}).", capture.info.device_name),
        );
    }
    let capture_ms = opened_after.as_millis() as u64;
    let ctx = SessionCtx {
        session_id: session_id.clone(),
        provider: provider.clone(),
        model,
        mode: settings.voice.insertion_mode.clone(),
        target,
        target_policy: settings.voice.target_policy.clone(),
        clipboard_fallback: settings.voice.clipboard_fallback,
        save_history: settings.voice.save_history,
        hold: origin == PUSH_TO_TALK,
        started: t0,
        device: capture.info.device_name.clone(),
        writing: Mutex::new(writing),
        expected,
        idle: match settings.voice.idle_stop_minutes {
            0 => None,
            m => Some(Duration::from_secs(u64::from(m) * 60)),
        },
        learn: settings.voice.learn && settings.voice.save_history,
        cancel_types: settings.voice.cancel_types,
    };
    tracing::info!(
        "dictation started via {origin} (provider {provider}, mode {}), microphone open after {capture_ms} ms",
        ctx.mode
    );
    emit_state(app, connecting(Some(ctx.device.clone())));
    *state.dictation.active.lock().map_err(|_| AppError::Internal("state lock".into()))? =
        Some(Active { capture: Some(capture), control: control_tx });
    state.dictation.running.fetch_add(1, Ordering::SeqCst);
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        run_session(app2.clone(), engine, audio_rx, control_rx, ctx, capture_ms).await;
        app2.state::<AppState>().dictation.running.fetch_sub(1, Ordering::SeqCst);
    });
    Ok(session_id)
}

/// Pauses or resumes the running session. The phrase spoken before the pause is still typed.
pub fn pause(app: &AppHandle, paused: bool) -> AppResult<()> {
    let state = app.state::<AppState>();
    {
        let guard = state.dictation.active.lock().map_err(|_| AppError::Internal("state lock".into()))?;
        let Some(capture) = guard.as_ref().and_then(|a| a.capture.as_ref()) else {
            return Err(AppError::Validation("Voice typing is not running.".into()));
        };
        capture.set_paused(paused);
    }
    state.dictation.update_snapshot(|s| s.paused = paused);
    // The time without speech is counted from here, not from before the pause.
    state.dictation.words_arrived();
    events::emit(app, events::DICTATION_PAUSED, paused);
    tracing::info!("dictation {}", if paused { "paused" } else { "resumed" });
    Ok(())
}

/// Stops listening and finalizes (waits for the provider's final text).
pub async fn stop(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    let capture = {
        let mut guard = state.dictation.active.lock().map_err(|_| AppError::Internal("state lock".into()))?;
        match guard.as_mut() {
            Some(a) => {
                let capture = a.capture.take();
                // Asked again while the last words are on their way: do not wait for corrections.
                if capture.is_none() && state.settings().voice.cancel_types {
                    let _ = a.control.try_send(Control::Cancel);
                }
                capture
            }
            None => return Ok(()),
        }
    };
    if let Some(c) = capture {
        // Joining audio threads blocks briefly: keep it off the async workers.
        let _ = tauri::async_runtime::spawn_blocking(move || c.stop()).await;
    }
    Ok(())
}

/// Ends the session at once. What was recognised so far is typed without waiting for corrections, or thrown away, as
/// chosen in the settings. A second call while the session finishes stops all waiting.
pub async fn cancel(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    let (capture, control) = {
        let mut guard = state.dictation.active.lock().map_err(|_| AppError::Internal("state lock".into()))?;
        match guard.as_mut() {
            Some(a) => (a.capture.take(), Some(a.control.clone())),
            None => return Ok(()),
        }
    };
    if let Some(c) = control {
        let _ = c.send(Control::Cancel).await;
    }
    if let Some(c) = capture {
        let _ = tauri::async_runtime::spawn_blocking(move || c.stop()).await;
    }
    Ok(())
}

pub async fn toggle(app: &AppHandle, origin: &str) -> AppResult<()> {
    let active = app.state::<AppState>().dictation.is_active();
    if active {
        stop(app).await
    } else {
        start(app, origin).map(|_| ())
    }
}

/// A confirmed phrase on its way to the text box, in speaking order.
struct Outgoing {
    item_id: String,
    text: String,
    /// It continues the sentence before it, so that sentence's full stop goes.
    goes_on: bool,
    /// Being worked on; until then `text` is what was recognised.
    formatting: Option<Work>,
}

/// A phrase ready to be shown and typed.
struct Ready {
    item_id: String,
    text: String,
    /// Spaced as typed.
    piece: String,
    goes_on: bool,
}

/// Separates an item id from the number of the part that was used early.
const EARLY: char = '~';

struct Transcript {
    order: Vec<String>,
    finals: HashMap<String, String>,
    /// Unconfirmed words by item, in a fixed order.
    partials: BTreeMap<String, String>,
    /// What was already used of an item that the provider has not finished yet.
    used_early: HashMap<String, (String, u32)>,
    /// Nobody waits for corrections any more: phrases go out as they are.
    as_is: bool,
    /// The user ended the session and wants the text now.
    hurry: bool,
    inserted_upto: usize,
    full_text: String,
    outgoing: VecDeque<Outgoing>,
    /// What was shown and typed: `full_text` after the text step.
    out_text: String,
    /// Languages the provider named.
    languages: Vec<String>,
    /// Confirmed text not yet typed: the shortcut keys are still held.
    untyped: String,
    /// `untyped` continues the sentence typed before it, whose full stop has to go.
    untyped_goes_on: bool,
    /// Where and when text was typed last.
    typed_at: Option<Stamp>,
    /// Sound of the phrase that is being confirmed now, with its sample rate.
    sound: Option<(Vec<u8>, u32)>,
    /// The second hearing of the phrase that was spoken last, begun before its final text came.
    hearing: Option<Hearing>,
    /// Words typed into each app.
    apps: HashMap<String, i64>,
    /// The statistics of this session, kept up to date while it runs.
    counted: usage::Running,
    /// Length of `out_text` when it was counted last.
    counted_len: usize,
    commits_sent: u32,
    finals_received: u32,
    preview_notice_sent: bool,
    inserted_any: bool,
    insertion_failed: bool,
}

/// The pure part of a session: which text is final, in which order, and what is still to be typed.
/// Kept free of the app handle so its rules are unit-tested (see `tests` below).
impl Transcript {
    fn new() -> Self {
        Self {
            order: Vec::new(),
            finals: HashMap::new(),
            partials: BTreeMap::new(),
            used_early: HashMap::new(),
            as_is: false,
            hurry: false,
            inserted_upto: 0,
            full_text: String::new(),
            outgoing: VecDeque::new(),
            out_text: String::new(),
            languages: Vec::new(),
            untyped: String::new(),
            untyped_goes_on: false,
            typed_at: None,
            sound: None,
            hearing: None,
            apps: HashMap::new(),
            counted: usage::Running::default(),
            counted_len: 0,
            commits_sent: 0,
            finals_received: 0,
            preview_notice_sent: false,
            inserted_any: false,
            insertion_failed: false,
        }
    }

    /// Records a partial revision. A partial that arrives after its item is final is ignored (returns false):
    /// it must not reappear in the preview or keep the session waiting for a final that already came.
    fn on_partial(&mut self, item_id: String, text: String) -> bool {
        if self.finals.contains_key(&item_id) {
            return false;
        }
        let spoken = guard::without_code(&text);
        if guard::leaks_reasoning(&text) || (spoken.is_empty() && !text.is_empty()) {
            // Its earlier words ("for", before "for (int i") belong to the same made-up text.
            self.partials.remove(&item_id);
            return false;
        }
        let text = spoken.to_string();
        self.partials.insert(item_id, text);
        true
    }

    /// For an item whose beginning was already used: the words after it, under an id of their own.
    fn after_early(&self, item_id: String, text: String) -> (String, String) {
        match self.used_early.get(&item_id) {
            Some((said, n)) => (format!("{item_id}{EARLY}{n}"), early::rest(said, &text)),
            None => (item_id, text),
        }
    }

    /// Uses the unconfirmed words as they are, because the final text is late or will not come. Returns whether there
    /// were any.
    fn promote(&mut self) -> bool {
        let mut any = false;
        for (id, text) in std::mem::take(&mut self.partials) {
            if text.trim().is_empty() || !self.on_final(id.clone(), text.trim().to_string()) {
                continue;
            }
            any = true;
            let item = id.split(EARLY).next().unwrap_or(&id).to_string();
            let (said, n) = self.used_early.entry(item).or_default();
            *said = format!("{said} {}", text.trim()).trim().to_string();
            *n += 1;
        }
        any
    }

    /// Fixes the position of an item in the transcript (commit order).
    fn on_committed(&mut self, item_id: String) {
        if !self.order.contains(&item_id) {
            self.order.push(item_id);
        }
    }

    /// Records a final. A second final for the same item is ignored (returns false), so text is never typed twice.
    fn on_final(&mut self, item_id: String, text: String) -> bool {
        if self.finals.contains_key(&item_id) {
            return false;
        }
        self.finals_received += 1;
        self.partials.remove(&item_id);
        self.on_committed(item_id.clone());
        let text = self.without_repeats(text);
        self.finals.insert(item_id, text);
        true
    }

    /// Leaves out what a provider sent that was already typed: a model's own notes, and words of the last minutes that come
    /// again after a reconnect or together with the final text of a phrase that was used early. Nothing else is changed.
    fn without_repeats(&self, text: String) -> String {
        if guard::leaks_reasoning(&text) {
            tracing::info!("text that nobody said (a model's notes) was left out");
            return String::new();
        }
        let spoken = guard::without_code(&text);
        if spoken.len() < text.len() {
            tracing::info!("text that nobody said (program code) was left out");
        }
        let text = spoken.to_string();
        let tail: String = {
            let all: Vec<char> = self.full_text.chars().collect();
            all[all.len().saturating_sub(4000)..].iter().collect()
        };
        let skip = guard::repeated_words(&tail, &text);
        if skip == 0 {
            return text;
        }
        tracing::info!("{skip} word(s) that were typed a moment ago came again and were left out");
        // Words are cut by their position: the text keeps its own spacing and punctuation.
        let mut rest = text.as_str();
        for _ in 0..skip {
            rest = rest.trim_start();
            rest = rest.trim_start_matches(|c: char| !c.is_whitespace());
        }
        rest.trim().to_string()
    }

    /// Waits until the oldest phrase has been formatted; pending forever when there is nothing to wait for.
    async fn formatted(&mut self) {
        let Some(o) = self.outgoing.front_mut() else { return std::future::pending().await };
        let Some(work) = o.formatting.as_mut() else { return std::future::pending().await };
        if let Ok(Some(better)) = (&mut work.task).await {
            o.text = better.text;
            o.goes_on = better.goes_on;
        }
        o.formatting = None;
    }

    /// The next phrase in order that is ready to go out. `as_is` stops waiting for the formatting.
    fn next_out(&mut self, as_is: bool) -> Option<Ready> {
        if self.outgoing.front()?.formatting.is_some() && !as_is {
            return None;
        }
        let mut o = self.outgoing.pop_front()?;
        if let Some(work) = o.formatting.take() {
            work.task.abort();
            // Not corrected, but perhaps already heard a second time.
            if let Some(heard) = work.heard.lock().ok().and_then(|mut h| h.take()) {
                o.text = heard;
            }
        }
        let goes_on = o.goes_on && reopen(&mut self.out_text);
        let text = if o.goes_on && !goes_on && self.out_text.is_empty() {
            insertion::capitalised(o.text.trim_start_matches([',', ' ']))
        } else {
            o.text
        };
        let piece = insertion::join_piece(self.out_text.chars().last(), &text);
        self.out_text.push_str(&piece);
        Some(Ready { item_id: o.item_id, text, piece, goes_on })
    }

    /// Adds a piece to what still has to be typed.
    fn queue_typing(&mut self, r: &Ready) {
        if r.goes_on && self.untyped.is_empty() {
            self.untyped_goes_on = true;
        } else if r.goes_on {
            reopen(&mut self.untyped);
        }
        self.untyped.push_str(&r.piece);
    }

    /// Forgets what the broken connection had not confirmed; the audio is sent again on the next one.
    fn drop_unfinished(&mut self) {
        self.partials.clear();
        let finals = &self.finals;
        self.order.retain(|id| finals.contains_key(id));
        self.commits_sent = self.finals_received;
    }

    /// Appends the finals that are ready, in commit order, to the session text and returns `(item id, piece)`
    /// for each, the piece spaced as typed. Stops at the first item whose final has not arrived, unless
    /// `finishing`: then unfinished items are skipped.
    fn take_ready(&mut self, finishing: bool) -> Vec<(String, String)> {
        let mut pieces = Vec::new();
        let mut seen = HashSet::new();
        while self.inserted_upto < self.order.len() {
            let id = self.order[self.inserted_upto].clone();
            if !seen.insert(id.clone()) {
                break;
            }
            let Some(text) = self.finals.get(&id).cloned() else {
                if finishing {
                    // Never-finalized item at the end: skip it (its partial was not final).
                    self.inserted_upto += 1;
                    continue;
                }
                break;
            };
            self.inserted_upto += 1;
            let piece = insertion::join_piece(self.full_text.chars().last(), &text);
            if piece.is_empty() {
                continue;
            }
            self.full_text.push_str(&piece);
            pieces.push((id, piece));
        }
        pieces
    }
}

async fn run_session(
    app: AppHandle,
    engine: Engine,
    mut audio_rx: mpsc::Receiver<AudioMsg>,
    mut control_rx: mpsc::Receiver<Control>,
    ctx: SessionCtx,
    capture_ms: u64,
) {
    let mut metrics = LatencyMetrics {
        session_id: ctx.session_id.clone(),
        provider: ctx.provider.clone(),
        model: ctx.model.clone(),
        capture_started_ms: Some(capture_ms),
        ..Default::default()
    };
    let mut t = Transcript::new();
    let rate = match &engine {
        Engine::Cloud(p) => p.sample_rate(),
        Engine::Local(_) => local::RATE,
    };
    let mut diag = LiveDiagnostics::new(&ctx.provider, &ctx.model, "dictation", rate);
    let host = AppHost { app: &app, ctx: &ctx };
    let dictation = &app.state::<AppState>().dictation;
    dictation.words_arrived();
    dictation.idle_stopped.store(false, Ordering::SeqCst);
    let idle_watch = ctx.idle.map(|limit| tauri::async_runtime::spawn(stop_when_idle(app.clone(), limit)));
    let mut outcome = match engine {
        Engine::Cloud(mut p) => {
            let timeouts = Timeouts::default();
            session_loop(&host, p.as_mut(), &mut audio_rx, &mut control_rx, &mut metrics, &mut t, &mut diag, timeouts)
                .await
        }
        Engine::Local(l) => local_loop(&host, l, &mut audio_rx, &mut control_rx, &mut metrics, &mut t, &mut diag).await,
    };

    if let Some(w) = idle_watch {
        w.abort();
    }
    // Drain any audio still queued so the capture worker can never block on a full channel.
    audio_rx.close();
    let state = app.state::<AppState>();
    // The session stays active until its last words are typed, so that cancelling can still hurry them.
    let leftover_capture =
        state.dictation.active.lock().ok().and_then(|mut g| g.as_mut().and_then(|a| a.capture.take()));
    if let Some(c) = leftover_capture {
        let o = tauri::async_runtime::spawn_blocking(move || c.stop()).await;
        if let Ok(o) = o {
            metrics.dropped_audio_chunks = o.dropped_chunks;
        }
    }
    if matches!(outcome, Ok(false)) && ctx.cancel_types && !(t.full_text.is_empty() && t.finals.is_empty()) {
        outcome = Ok(true);
    }
    metrics.completed_ms = Some(ctx.started.elapsed().as_millis() as u64);
    metrics.utterances = t.finals_received;

    let (final_state, error) = match &outcome {
        Ok(true) => ("idle", None),
        Ok(false) => ("cancelled", None),
        Err(e) => ("error", Some(e.to_string())),
    };
    match &outcome {
        Ok(_) => diag.enter(LiveStage::Completed),
        Err(AppError::Provider(e)) => diag.fail(e.kind.as_str(), &e.message),
        Err(e) => diag.fail(e.kind(), &e.to_string()),
    }
    // A session cancelled before it was ready proves nothing about the provider.
    if outcome.is_err() || diag.setup_confirmed {
        remember_outcome(&state, &diag, t.finals_received > 0);
    }

    let style = ctx.writing().style;
    if outcome.is_ok() || !t.full_text.is_empty() {
        // Flush everything finalized (in order) for live mode; insert all for on-stop mode.
        if matches!(outcome, Ok(true)) {
            finish_phrases(&app, &ctx, &mut t, &mut control_rx).await;
            if ctx.mode == "onStop" && !t.out_text.trim().is_empty() {
                let text = t.out_text.trim().to_string();
                insert_with_policy(&app, &ctx, &mut t, text, None).await;
            }
        }
    }
    if let Ok(mut active) = state.dictation.active.lock() {
        *active = None;
    }
    // After an error or a cancel, finals that arrived but were waiting for an earlier utterance are kept: shown and
    // saved, but not typed (B-22).
    let mut untyped_finals = !t.untyped.is_empty();
    if !matches!(outcome, Ok(true)) {
        for (item_id, piece) in t.take_ready(true) {
            let text = style.on_this_pc(piece.trim());
            t.outgoing.push_back(Outgoing { item_id, text, goes_on: false, formatting: None });
        }
        while let Some(r) = t.next_out(true) {
            untyped_finals = true;
            show_final(&app, &ctx, &r);
        }
    }
    // Errors are reported once, through the final dictation state below.
    let text = t.out_text.trim().to_string();
    let recognised = t.full_text.trim().to_string();
    let no_words = text.is_empty();
    let ending = match outcome {
        Ok(true) => Ending::Finished,
        Ok(false) => Ending::Cancelled,
        Err(_) => Ending::Failed,
    };
    if clipboard_at_end(ending, &ctx.mode, t.insertion_failed, untyped_finals, ctx.clipboard_fallback, !text.is_empty())
    {
        copy_to_clipboard(&app, &text);
    } else if cfg!(target_os = "android") && ending == Ending::Finished && !t.inserted_any && !text.is_empty() {
        // Android without the Voiscription keyboard open: the words are copied, ready to paste where they belong.
        copy_on_phone(&app, &text);
    }
    let languages = languages_of(&ctx, &t, &recognised);
    if !text.is_empty() {
        count(&app, &ctx, &mut t, &languages);
    }
    if ctx.save_history && !text.is_empty() {
        let when = chrono::Local::now().format("%Y-%m-%d %H:%M");
        let into = style.translate.as_deref().and_then(crate::language::target);
        let into = into.map(|(name, _)| format!(" in {name}")).unwrap_or_default();
        let title = format!("Dictation {when}{into}{}", if ending == Ending::Cancelled { " (cancelled)" } else { "" });
        let segments: Vec<NewSegment> = t
            .order
            .iter()
            .filter_map(|id| t.finals.get(id))
            .filter(|s| !s.trim().is_empty())
            .map(|s| NewSegment { text: s.trim().to_string(), start_ms: None, end_ms: None, speaker: None })
            .collect();
        if ctx.learn {
            let own_words = if style.translate.is_some() { &recognised } else { &text };
            if let Err(e) = learned::from_session(&state.db, own_words, &languages) {
                tracing::warn!("learning from the session failed: {e}");
            }
        }
        let res = transcripts::insert_completed(
            &state.db,
            &NewTranscript {
                title,
                source_type: "dictation".into(),
                source_id: None,
                source_path: None,
                text: recognised.clone(),
                detected_language: (!languages.is_empty()).then(|| languages.join(", ")),
                provider: ctx.provider.clone(),
                model: ctx.model.clone(),
                duration_ms: Some(ctx.started.elapsed().as_millis() as i64),
                segments,
            },
        );
        // The recognised words stay available as the original.
        let res = res.and_then(|id| {
            if text == recognised {
                return Ok(());
            }
            transcripts::accept_enhanced(&state.db, &id, &text)
        });
        match res {
            Ok(()) => emit(&app, events::LIBRARY_CHANGED, ()),
            Err(e) => tracing::warn!("saving dictation failed: {e}"),
        }
    }
    if metrics.dropped_audio_chunks > 0 {
        notice(&app, "warning", "The computer could not keep up with the microphone; a little audio may be missing.");
    }
    tracing::info!(
        "dictation finished: state={final_state} utterances={} ready={:?}ms first_partial={:?}ms first_final={:?}ms",
        metrics.utterances,
        metrics.socket_ready_ms,
        metrics.first_partial_ms,
        metrics.first_final_ms
    );
    emit(&app, events::DICTATION_METRICS, metrics.clone());
    state.dictation.push_metrics(metrics);
    emit_state(
        &app,
        DictationStatePayload {
            session_id: ctx.session_id.clone(),
            state: final_state,
            stage: diag.stage(),
            lag_ms: None,
            provider: ctx.provider.clone(),
            mode: ctx.mode.clone(),
            text: Some(text),
            error,
            device: Some(ctx.device.clone()),
        },
    );
    crate::hotkeys::set_cancel_shortcut(&app, false);
    let app2 = app.clone();
    let session_id = ctx.session_id.clone();
    let delay = widget_hide_delay(final_state, no_words || state.dictation.idle_stopped.load(Ordering::SeqCst));
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        let dictation = &app2.state::<AppState>().dictation;
        // Hide only if no newer session has started (or ended) since: its message must stay readable.
        let still_this_session = dictation.snapshot().state.map(|s| s.session_id == session_id).unwrap_or(true);
        if !dictation.is_active() && still_this_session {
            crate::widget::hide(&app2);
        }
    });
}

/// How long the widget stays up after a session ends. An error must stay readable while the main window may be
/// hidden (the widget's own Hide button dismisses it earlier); a normal end clears quickly.
fn widget_hide_delay(final_state: &str, has_message: bool) -> Duration {
    if final_state == "error" {
        Duration::from_secs(8)
    } else if final_state == "idle" && has_message {
        // "No words were recognised" and the automatic stop have to be readable too.
        Duration::from_secs(4)
    } else {
        Duration::from_millis(1400)
    }
}

/// A paused session ends after this time.
const PAUSED_LIMIT: Duration = Duration::from_secs(15 * 60);

/// Stops the session, as the stop button does, once no words have arrived for `limit`. The microphone never stays open
/// because somebody forgot it.
async fn stop_when_idle(app: AppHandle, usual: Duration) {
    let dictation = &app.state::<AppState>().dictation;
    let mut limit;
    loop {
        // Paused on purpose, for a telephone call perhaps. It still ends some time: the connection stays open.
        limit = if dictation.snapshot().paused { usual.max(PAUSED_LIMIT) } else { usual };
        let quiet = dictation.last_words.lock().ok().and_then(|t| *t).map(|t| t.elapsed()).unwrap_or_default();
        if quiet < limit {
            // Pausing changes the limit, so look again now and then.
            tokio::time::sleep((limit - quiet).min(Duration::from_secs(30))).await;
            continue;
        }
        // While it connects or finishes there is nothing to stop.
        if dictation.snapshot().state.is_some_and(|s| s.state == "listening") {
            break;
        }
        dictation.words_arrived();
    }
    let minutes = limit.as_secs() / 60;
    tracing::info!("no words for {minutes} min: stopping voice typing");
    dictation.idle_stopped.store(true, Ordering::SeqCst);
    let unit = if minutes == 1 { "minute" } else { "minutes" };
    notice(&app, "warning", format!("Voice typing stopped after {minutes} {unit} without speech. Your text is kept."));
    if let Err(e) = stop(&app).await {
        tracing::warn!("automatic stop failed: {e}");
    }
}

/// What the session loops need from the app. The app implements it with events, typing and the snapshot;
/// tests implement it with plain vectors, so the loops run against mock servers without a window.
trait Host: Sync {
    fn state(&self, state: &'static str, stage: LiveStage, lag_ms: Option<u64>);
    fn notice(&self, level: &'static str, message: &str);
    fn partial(&self, item_id: &str, text: &str);
    /// The session is ready for the first time.
    fn listening(&self);
    fn elapsed_ms(&self) -> u64;
    /// Whether cancelling keeps and types the words recognised so far.
    fn cancel_types(&self) -> bool {
        true
    }
    /// Whether the text step listens to the phrases itself.
    fn wants_sound(&self) -> bool {
        false
    }
    /// Starts the second hearing of a phrase whose end was just noticed.
    fn hear(&self, _before: &str, _pcm: &[u8], _rate: u32) -> Option<Hearing> {
        None
    }
    fn flush(&self, t: &mut Transcript, finishing: bool) -> impl std::future::Future<Output = ()> + Send;
}

struct AppHost<'a> {
    app: &'a AppHandle,
    ctx: &'a SessionCtx,
}

impl Host for AppHost<'_> {
    fn state(&self, state: &'static str, stage: LiveStage, lag_ms: Option<u64>) {
        emit_state(
            self.app,
            DictationStatePayload {
                session_id: self.ctx.session_id.clone(),
                state,
                stage,
                lag_ms,
                provider: self.ctx.provider.clone(),
                mode: self.ctx.mode.clone(),
                text: None,
                error: None,
                device: Some(self.ctx.device.clone()),
            },
        );
    }
    fn notice(&self, level: &'static str, message: &str) {
        notice(self.app, level, message);
    }
    fn partial(&self, item_id: &str, text: &str) {
        if !text.trim().is_empty() {
            self.app.state::<AppState>().dictation.words_arrived();
        }
        events::emit_visible(
            self.app,
            events::TRANSCRIPTION_PARTIAL,
            TextPayload { session_id: &self.ctx.session_id, item_id, text, goes_on: false },
        );
        self.app.state::<AppState>().dictation.update_snapshot(|s| s.apply_partial(text));
    }
    fn listening(&self) {
        self.app.state::<AppState>().dictation.words_arrived();
        crate::hotkeys::set_cancel_shortcut(self.app, true);
    }
    fn elapsed_ms(&self) -> u64 {
        self.ctx.started.elapsed().as_millis() as u64
    }
    fn cancel_types(&self) -> bool {
        self.ctx.cancel_types
    }
    fn wants_sound(&self) -> bool {
        self.ctx.writing().smart.is_some_and(|s| s.listens())
    }
    fn hear(&self, before: &str, pcm: &[u8], rate: u32) -> Option<Hearing> {
        self.ctx.writing().smart?.hear(before, pcm, rate)
    }
    async fn flush(&self, t: &mut Transcript, finishing: bool) {
        flush_inserts(self.app, self.ctx, t, finishing).await;
    }
}

/// A connection lasts about ten minutes, so this allows many hours.
const MAX_RECONNECTS: u32 = 120;
/// Connections that break one after the other without a single confirmed phrase before the session gives up.
const MAX_DROPS: u32 = 5;
/// After the last audio, how long to wait for a provider that does not announce the end of its results.
const QUIET_AFTER_END: Duration = Duration::from_millis(1500);
const QUIET_AFTER_EVENT: Duration = Duration::from_millis(700);
/// The same while speech was sent whose text has not arrived. The first words can take several seconds.
const UNANSWERED_SPEECH: Duration = Duration::from_secs(6);
const UNANSWERED_AFTER_EVENT: Duration = Duration::from_millis(2500);
/// After a pause the provider was asked for the final text. If it has not come after this long, the unconfirmed words are
/// used, unless they changed a moment ago (somebody is still speaking).
const FINAL_AFTER_PAUSE: Duration = Duration::from_millis(1400);
const WORDS_AT_REST: Duration = Duration::from_millis(800);
/// After a pause the provider got no words at all (not even unconfirmed ones) for this long, although speech was sent. Some
/// providers then only answer when new sound arrives, so the text would appear late, after the next words. The connection is
/// renewed and the unanswered sound is sent again, as after a lost connection.
const SILENT_LIMIT: Duration = Duration::from_secs(6);
/// The same while the speaker is still talking: speech was sent and not one word came back for this long. Normal answers come
/// within a few seconds, so the connection is probably stuck (the log showed first words after 13 s in one session).
const HEARD_LIMIT: Duration = Duration::from_secs(10);
/// How long the sound of the next phrase waits for the final text of the last one.
const WAIT_FOR_FINAL: Duration = Duration::from_millis(2500);
/// The same once the microphone has stopped: time for the last words to arrive and settle.
const REST_AFTER_END: Duration = Duration::from_millis(1600);
/// Longest wait for recognition, and then for corrections, after the user cancelled.
const HURRY: Duration = Duration::from_millis(1800);
const HURRY_WRITING: Duration = Duration::from_millis(1500);
/// Longest wait for corrections of the last phrases after a normal stop.
const LAST_WRITING: Duration = Duration::from_millis(8000);
/// Audio kept for sending again after a broken connection.
const REPLAY_SECS: usize = 60;
const UNFINISHED: &str = "The provider did not send the text of the last words in time, so a few words may be missing.";

enum Sent {
    Pcm {
        loud: bool,
        bytes: Vec<u8>,
    },
    /// The end of a phrase was announced here.
    Commit,
}

/// Audio that was sent but whose text has not arrived yet.
struct Replay {
    sent: VecDeque<Sent>,
    bytes: usize,
    max_bytes: usize,
    /// Frames of silence that count as a pause between phrases (about half a second).
    pause: usize,
    floor: f64,
}

impl Replay {
    fn new(rate: u32, frame_ms: u32) -> Self {
        Self {
            sent: VecDeque::new(),
            bytes: 0,
            max_bytes: rate as usize * 2 * REPLAY_SECS,
            pause: (500 / frame_ms.max(1)).max(1) as usize,
            floor: 100.0,
        }
    }

    fn audio(&mut self, pcm: &[u8]) {
        let sum: f64 = pcm.chunks_exact(2).map(|b| f64::from(i16::from_le_bytes([b[0], b[1]])).powi(2)).sum();
        let rms = (sum / (pcm.len() / 2).max(1) as f64).sqrt();
        // The quietest recent sound is the background; it may rise slowly.
        self.floor = if rms < self.floor { rms.max(20.0) } else { (self.floor * 1.01).min(1000.0) };
        // Soft speech on a distant microphone is only two or three times as loud as the room.
        let loud = rms > (self.floor * 2.0).max(40.0);
        self.bytes += pcm.len();
        self.sent.push_back(Sent::Pcm { loud, bytes: pcm.to_vec() });
        while self.bytes > self.max_bytes {
            self.pop();
        }
    }

    fn pop(&mut self) -> bool {
        match self.sent.pop_front() {
            Some(Sent::Pcm { bytes, .. }) => {
                self.bytes -= bytes.len();
                true
            }
            Some(Sent::Commit) => false,
            None => false,
        }
    }

    /// How many entries belong to a phrase that was just confirmed: up to where its end was announced, or else
    /// everything up to the last pause, because what follows the pause belongs to the next phrase.
    fn phrase_end(&self) -> usize {
        let (mut run, mut keep_from, mut spoken) = (0, self.sent.len(), false);
        for (i, s) in self.sent.iter().enumerate() {
            match s {
                Sent::Pcm { loud: false, .. } => {
                    run += 1;
                    if run >= self.pause {
                        keep_from = i + 1;
                    }
                }
                Sent::Pcm { .. } => (run, spoken) = (0, true),
                Sent::Commit if spoken => return i + 1,
                Sent::Commit => run = 0,
            }
        }
        keep_from
    }

    /// Somebody spoke after the last phrase end that was announced.
    fn speech_after_mark(&self) -> bool {
        self.sent
            .iter()
            .rev()
            .take_while(|s| !matches!(s, Sent::Commit))
            .any(|s| matches!(s, Sent::Pcm { loud: true, .. }))
    }

    /// The end of a phrase was announced whose text has not come.
    fn marked(&self) -> bool {
        matches!(self.sent.get(self.phrase_end().wrapping_sub(1)), Some(Sent::Commit))
    }

    /// A final arrived: its audio is done. With client commits that is everything up to the oldest commit.
    fn settled(&mut self, client_commits: bool) {
        if client_commits {
            while self.pop() {}
            return;
        }
        for _ in 0..self.phrase_end() {
            self.pop();
        }
    }

    /// The sound of the phrase that was just confirmed, without the silence before it. Empty when there was no speech.
    fn phrase(&self) -> Vec<u8> {
        let sent = || self.sent.iter().take(self.phrase_end());
        let Some(first) = sent().position(|s| matches!(s, Sent::Pcm { loud: true, .. })) else { return Vec::new() };
        // A little before the first loud frame: soft consonants and quiet first words.
        sent()
            .skip(first.saturating_sub(5))
            .filter_map(|s| match s {
                Sent::Pcm { bytes, .. } => Some(bytes.as_slice()),
                Sent::Commit => None,
            })
            .collect::<Vec<_>>()
            .concat()
    }

    /// At least 200 ms of sound clearly above the background.
    fn has_speech(&self) -> bool {
        let loud = self.sent.iter().filter(|s| matches!(s, Sent::Pcm { loud: true, .. })).count();
        loud * 5 >= self.pause * 2
    }
}

/// Failures of a running session that a new connection may solve. Refusals (key, quota, request) are final.
fn can_recover(kind: ProviderErrorKind) -> bool {
    use ProviderErrorKind::*;
    matches!(kind, Server | Network | Timeout | SetupTimeout | Closed | SessionExpired)
}

fn no_partials(t: &Transcript) -> bool {
    t.partials.values().all(|p| p.trim().is_empty())
}

fn text_messages(all: Vec<String>) -> Vec<Message> {
    all.into_iter().map(|m| Message::Text(m.into())).collect()
}

/// A failed write usually means the server closed first: prefer its stated reason.
async fn send_failure(
    protocol: &mut dyn LiveProtocol,
    diag: &mut LiveDiagnostics,
    ws: &mut session::Ws,
    e: tokio_tungstenite::tungstenite::Error,
) -> ProviderError {
    for _ in 0..20 {
        match tokio::time::timeout(Duration::from_millis(500), ws.next()).await {
            Ok(m) => {
                if let Incoming::Closed(reason) = session::decode(protocol, diag, m) {
                    return reason;
                }
            }
            Err(_) => break,
        }
    }
    session::map_ws_error(protocol.provider(), e)
}

/// Why the loop over one connection ended without ending the session.
enum Next {
    /// The provider announced the end of the connection and everything sent was settled.
    Moved,
    Broken(ProviderError),
}

/// Runs a cloud live session. Returns Ok(true) when finished normally, Ok(false) when cancelled.
#[allow(clippy::too_many_arguments)]
async fn session_loop<H: Host>(
    host: &H,
    protocol: &mut dyn LiveProtocol,
    audio_rx: &mut mpsc::Receiver<AudioMsg>,
    control_rx: &mut mpsc::Receiver<Control>,
    metrics: &mut LatencyMetrics,
    t: &mut Transcript,
    diag: &mut LiveDiagnostics,
    timeouts: Timeouts,
) -> AppResult<bool> {
    type At = tokio::time::Instant;
    let mut audio_since_commit = false;
    let mut opened = false;
    // The microphone has stopped; only results are awaited.
    let mut ending = false;
    // When the speaker paused and the provider was asked for the final text.
    let mut paused_at: Option<At> = None;
    let mut last_pause: Option<At> = None;
    // Since when speech sent before a pause has had no words back at all.
    let mut silent_since: Option<At> = None;
    // Since when speech has been sent with no words back at all (also while the speaker has not paused yet).
    let mut heard_since: Option<At> = None;
    let mut words_at = At::now();
    let mut ended_at = At::now();
    let mut replay = Replay::new(protocol.sample_rate(), protocol.frame_ms());
    let mut drops = 0u32;
    let mut finals_at_drop = 0u32;

    loop {
        let mut failures = 0u32;
        let (mut ws, extra) = loop {
            let on_stage = |s| {
                if opened {
                    host.state("listening", LiveStage::Reconnecting, None)
                } else {
                    host.state("connecting", s, None)
                }
            };
            let result = tokio::select! {
                r = session::open(protocol, timeouts, diag, &on_stage) => r,
                Some(Control::Cancel) = control_rx.recv() => return Ok(false),
            };
            let e = match result {
                Ok(x) => break x,
                Err(e) => e,
            };
            failures += 1;
            // A refused resumption handle must not end the dictation: try once more without it.
            let had_handle = protocol.forget_resume();
            let transient = matches!(e.kind, ProviderErrorKind::Network | ProviderErrorKind::Server)
                || (opened && can_recover(e.kind));
            if failures >= if opened { 6 } else { 3 } || !(had_handle || transient) {
                return Err(AppError::Provider(e));
            }
            tracing::info!("live connection attempt {failures} failed ({}), retrying", e.kind.as_str());
            let jitter = u64::from(chrono::Utc::now().timestamp_subsec_millis() % 250);
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis((400 << (failures - 1)) + jitter)) => {}
                Some(Control::Cancel) = control_rx.recv() => return Ok(false),
            }
        };
        diag.enter(LiveStage::Streaming);
        if !ending {
            host.state("listening", LiveStage::Streaming, None);
        }
        if !opened {
            opened = true;
            metrics.socket_ready_ms = Some(host.elapsed_ms());
            host.listening();
        }
        for ev in extra {
            handle_event(host, metrics, t, ev).await;
        }

        let quiet_end = !protocol.client_commits() && !protocol.finishes_explicitly();
        let mut end_deadline = At::now();
        let mut settle_at = At::now();
        // Set by goAway: (earliest, latest) time to move to a new connection. Audio waits in the queue meanwhile.
        let mut drain: Option<(At, At)> = None;
        // The end of the audio, still to be announced on this connection: `Some(pending speech)`.
        let mut announce_end = ending.then_some(false);
        let mut send_error = None;
        // After a pause: sound of the next phrase that waits until the provider has finished the last one, at most until
        // the time given.
        let mut waiting: Option<(At, Vec<Message>)> = None;
        let mut send_waiting = false;

        // Then audio whose text was lost with the previous connection (empty on the first one).
        let mut first: Vec<Message> = text_messages(protocol.opening_messages());
        for s in &replay.sent {
            match s {
                Sent::Pcm { bytes, .. } => first.push(protocol.audio_message(bytes)),
                // Without a commit message it stays one phrase: with its sound sent at once, the server could not
                // keep two apart.
                Sent::Commit => {
                    if let Some(c) = protocol.commit_message() {
                        t.commits_sent += 1;
                        first.push(Message::Text(c.into()));
                    }
                }
            }
        }
        for message in first {
            if let Err(e) = ws.send(message).await {
                send_error = Some(e);
                break;
            }
        }

        let next = loop {
            if let Some(e) = send_error.take() {
                break Next::Broken(send_failure(protocol, diag, &mut ws, e).await);
            }
            if std::mem::take(&mut send_waiting) {
                if let Some((_, sound)) = waiting.take() {
                    for m in text_messages(protocol.opening_messages()).into_iter().chain(sound) {
                        if let Err(e) = ws.send(m).await {
                            send_error = Some(e);
                            break;
                        }
                    }
                    continue;
                }
            }
            // Words that still wait have to be sent first. Silence need not be.
            let words_wait = waiting.is_some() && replay.speech_after_mark() && !t.hurry;
            if let Some(pending) = announce_end.take_if(|_| !words_wait) {
                let nothing_open = waiting.is_some() && !replay.speech_after_mark();
                if waiting.is_some() && !nothing_open {
                    send_waiting = true;
                    announce_end = Some(pending);
                    continue;
                }
                waiting = None;
                ending = true;
                let end = if nothing_open { Vec::new() } else { protocol.end_messages(pending) };
                if protocol.client_commits() && !end.is_empty() {
                    t.commits_sent += 1;
                    replay.sent.push_back(Sent::Commit);
                }
                for m in end {
                    if let Err(e) = ws.send(Message::Text(m.into())).await {
                        send_error = Some(e);
                        break;
                    }
                }
                let now = At::now();
                ended_at = now;
                end_deadline = now + if t.hurry { HURRY } else { Duration::from_secs(8) };
                settle_at = now + if replay.has_speech() { UNANSWERED_SPEECH } else { QUIET_AFTER_END };
                diag.enter(LiveStage::Closing);
                host.state("finishing", LiveStage::Closing, None);
                continue;
            }
            if ending && protocol.client_commits() && t.finals_received >= t.commits_sent {
                let _ = ws.close(None).await;
                return Ok(true);
            }
            let wake = if ending {
                // Words that no longer change are as good as final.
                let at_rest = if no_partials(t) { settle_at } else { words_at.max(ended_at) + REST_AFTER_END };
                Some(if quiet_end { at_rest.min(end_deadline) } else { end_deadline })
            } else {
                drain.map(|(min, max)| if no_partials(t) { min } else { max })
            };
            let late = paused_at
                .filter(|_| !ending && drain.is_none() && !no_partials(t))
                .map(|at| (at + FINAL_AFTER_PAUSE).max(words_at + WORDS_AT_REST));
            let silence_deadline = [silent_since.map(|s| s + SILENT_LIMIT), heard_since.map(|s| s + HEARD_LIMIT)]
                .into_iter()
                .flatten()
                .min();
            tokio::select! {
                biased;
                Some(Control::Cancel) = control_rx.recv() => {
                    if !host.cancel_types() {
                        let _ = ws.close(None).await;
                        return Ok(false);
                    }
                    if std::mem::replace(&mut t.hurry, true) {
                        t.promote();
                        let _ = tokio::time::timeout(Duration::from_millis(300), ws.close(None)).await;
                        return Ok(true);
                    }
                    // The microphone stops now; what it already heard still gets its short chance.
                    if ending {
                        end_deadline = end_deadline.min(At::now() + HURRY);
                    }
                }
                _ = tokio::time::sleep_until(late.unwrap_or_else(At::now)), if late.is_some() => {
                    tracing::info!("the final text is late: using the words as they are");
                    if host.wants_sound() {
                        t.sound = Some((replay.phrase(), protocol.sample_rate()));
                    }
                    paused_at = None;
                    if t.promote() {
                        replay.settled(false);
                        host.flush(t, false).await;
                    }
                }
                _ = tokio::time::sleep_until(silence_deadline.unwrap_or_else(At::now)), if silence_deadline.is_some() && !ending && drain.is_none() => {
                    let after_pause = silent_since.is_some();
                    // Laughing brings no words, so it looks like a stalled provider. The second listening decides: when it
                    // hears only laughter, that is written and the connection stays.
                    if after_pause && host.wants_sound() {
                        let sound = replay.phrase();
                        let laugh = match host.hear(&t.full_text, &sound, protocol.sample_rate()).filter(|_| !sound.is_empty()) {
                            Some(h) => h.words().await.map(|w| w.text.trim().to_string()).filter(|w| hearing::is_laughter(w)),
                            None => None,
                        };
                        if let Some(laugh) = laugh {
                            tracing::info!("a stretch of laughing without words: written from the second listening");
                            silent_since = None;
                            heard_since = None;
                            paused_at = None;
                            replay.settled(false);
                            if t.on_final(format!("laugh-{}", t.finals.len()), laugh) {
                                host.flush(t, false).await;
                            }
                            continue;
                        }
                    }
                    silent_since = None;
                    heard_since = None;
                    tracing::info!(
                        "no words came back for {} s {}: reconnecting and sending the sound again",
                        if after_pause { SILENT_LIMIT.as_secs() } else { HEARD_LIMIT.as_secs() },
                        if after_pause { "after a pause" } else { "while speech was being sent" }
                    );
                    let _ = tokio::time::timeout(Duration::from_secs(1), ws.close(None)).await;
                    break Next::Broken(ProviderError::new(
                        protocol.provider(),
                        ProviderErrorKind::Closed,
                        "The provider did not answer after a pause.",
                    ));
                }
                msg = audio_rx.recv(), if !ending && drain.is_none() && announce_end.is_none() => match msg {
                    Some(AudioMsg::Pcm(bytes)) => {
                        replay.audio(&bytes);
                        if matches!(replay.sent.back(), Some(Sent::Pcm { loud: true, .. })) && replay.has_speech() {
                            heard_since = heard_since.or(Some(At::now()));
                        }
                        audio_since_commit = true;
                        let message = protocol.audio_message(&bytes);
                        if let Some((_, sound)) = waiting.as_mut() {
                            sound.push(message);
                        } else if let Err(e) = ws.send(message).await {
                            send_error = Some(e);
                        } else {
                            metrics.first_audio_sent_ms.get_or_insert_with(|| host.elapsed_ms());
                        }
                    }
                    Some(AudioMsg::Commit) => {
                        if protocol.client_commits() && audio_since_commit {
                            if let Some(c) = protocol.commit_message() {
                                replay.sent.push_back(Sent::Commit);
                                t.commits_sent += 1;
                                send_error = ws.send(Message::Text(c.into())).await.err();
                            }
                            audio_since_commit = false;
                        } else if !protocol.pause_messages().is_empty() && audio_since_commit {
                            let now = At::now();
                            // A noise gets no text. Its sound must not be taken for that of the next phrase.
                            let nothing_came = last_pause.is_some_and(|at| now - at > UNANSWERED_AFTER_EVENT);
                            if replay.marked() && no_partials(t) && nothing_came {
                                replay.settled(false);
                                t.hearing = None;
                            }
                            last_pause = Some(now);
                            paused_at = Some(now);
                            silent_since = silent_since.or(replay.has_speech().then_some(now));
                            let mut end = text_messages(protocol.pause_messages());
                            if let Some((_, sound)) = waiting.take() {
                                let open = text_messages(protocol.opening_messages());
                                end = open.into_iter().chain(sound).chain(end).collect();
                            }
                            if !protocol.opening_messages().is_empty() {
                                waiting = Some((now + WAIT_FOR_FINAL, Vec::new()));
                            }
                            replay.sent.push_back(Sent::Commit);
                            // The whole phrase is here: the second hearing need not wait for the final text.
                            if t.hearing.is_none() && host.wants_sound() {
                                t.hearing = host.hear(&t.full_text, &replay.phrase(), protocol.sample_rate());
                            }
                            for m in end {
                                if let Err(e) = ws.send(m).await {
                                    send_error = Some(e);
                                    break;
                                }
                            }
                        }
                    }
                    Some(AudioMsg::End { pending_speech }) => announce_end = Some(pending_speech && audio_since_commit),
                    None => announce_end = Some(false),
                },
                msg = ws.next() => match session::decode(protocol, diag, msg) {
                    Incoming::Nothing => {}
                    Incoming::Events(evs) => {
                        let mut broken = None;
                        for ev in evs {
                            match ev {
                                LiveEvent::Error(e) => {
                                    broken = Some(e);
                                    break;
                                }
                                LiveEvent::Finished => {
                                    if ending {
                                        let _ = ws.close(None).await;
                                        return Ok(true);
                                    }
                                    broken = Some(ProviderError::new(
                                        protocol.provider(),
                                        ProviderErrorKind::SessionExpired,
                                        "The provider ended the session early.",
                                    ));
                                    break;
                                }
                                LiveEvent::GoAway => {
                                    if !ending && drain.is_none() && protocol.can_reconnect() && diag.reconnects < MAX_RECONNECTS {
                                        // Ask for the words still being recognised, then move to a new connection.
                                        let mut last = text_messages(protocol.end_messages(false));
                                        if let Some((_, sound)) = waiting.take() {
                                            let open = text_messages(protocol.opening_messages());
                                            last = open.into_iter().chain(sound).chain(last).collect();
                                        }
                                        for m in last {
                                            let _ = ws.send(m).await;
                                        }
                                        let now = At::now();
                                        let wait = if replay.has_speech() { UNANSWERED_AFTER_EVENT } else { QUIET_AFTER_END };
                                        drain = Some((now + wait, now + Duration::from_secs(4)));
                                    }
                                }
                                other => {
                                    let mut is_final = matches!(other, LiveEvent::Final { .. });
                                    if let LiveEvent::Final { item_id, text } = &other {
                                        paused_at = None;
                                        // Everything in it was used already: the audio after it belongs to new words.
                                        let (_, rest) = t.after_early(item_id.clone(), text.clone());
                                        is_final = !t.used_early.contains_key(item_id) || !rest.is_empty();
                                    } else if matches!(other, LiveEvent::Partial { .. }) {
                                        words_at = At::now();
                                    }
                                    if matches!(other, LiveEvent::Partial { .. } | LiveEvent::Final { .. }) {
                                        silent_since = None;
                                        heard_since = None;
                                    }
                                    if is_final && host.wants_sound() && !protocol.client_commits() {
                                        t.sound = Some((replay.phrase(), protocol.sample_rate()));
                                    }
                                    send_waiting |= matches!(other, LiveEvent::Final { .. });
                                    handle_event(host, metrics, t, other).await;
                                    if is_final {
                                        // After goAway the provider was asked to finish everything it had.
                                        if drain.is_some() && !protocol.client_commits() {
                                            while !replay.sent.is_empty() {
                                                replay.pop();
                                            }
                                        } else {
                                            replay.settled(protocol.client_commits());
                                        }
                                    }
                                    let now = At::now();
                                    settle_at = now + if replay.has_speech() { UNANSWERED_AFTER_EVENT } else { QUIET_AFTER_EVENT };
                                    if let Some((min, max)) = drain.as_mut() {
                                        *min = (now + QUIET_AFTER_EVENT).min(*max);
                                    }
                                }
                            }
                        }
                        if let Some(e) = broken {
                            let _ = tokio::time::timeout(Duration::from_secs(1), ws.close(None)).await;
                            break Next::Broken(e);
                        }
                    }
                    Incoming::Closed(e) => {
                        let unfinished = !no_partials(t)
                            || t.finals_received < t.commits_sent
                            || replay.has_speech()
                            || (ending && protocol.finishes_explicitly());
                        if !unfinished && ending {
                            return Ok(true);
                        }
                        if !unfinished && drain.is_some() {
                            break Next::Moved;
                        }
                        break Next::Broken(e);
                    }
                },
                _ = t.formatted() => host.flush(t, false).await,
                _ = tokio::time::sleep_until(waiting.as_ref().map_or_else(At::now, |w| w.0)), if waiting.is_some() => {
                    send_waiting = true;
                }
                _ = tokio::time::sleep_until(wake.unwrap_or_else(At::now)), if wake.is_some() => {
                    if ending {
                        if host.wants_sound() && !no_partials(t) {
                            t.sound = Some((replay.phrase(), protocol.sample_rate()));
                        }
                        let used = t.promote();
                        if !t.hurry && !used && (t.finals_received < t.commits_sent || protocol.finishes_explicitly()) {
                            host.notice("warning", UNFINISHED);
                        }
                    }
                    let unfinished = !no_partials(t) || t.finals_received < t.commits_sent;
                    let _ = tokio::time::timeout(Duration::from_secs(1), ws.close(None)).await;
                    if ending {
                        return Ok(true);
                    }
                    tracing::info!("live session moving to a new connection after goAway");
                    if unfinished || replay.has_speech() {
                        break Next::Broken(ProviderError::new(
                            protocol.provider(),
                            ProviderErrorKind::SessionExpired,
                            "The connection reached its time limit.",
                        ));
                    }
                    break Next::Moved;
                }
            }
        };

        diag.reconnects += 1;
        match next {
            Next::Moved => {
                while !replay.sent.is_empty() {
                    replay.pop();
                }
                audio_since_commit = false;
            }
            Next::Broken(e) => {
                if t.finals_received > finals_at_drop {
                    drops = 0;
                }
                finals_at_drop = t.finals_received;
                drops += 1;
                if !can_recover(e.kind) || diag.reconnects > MAX_RECONNECTS {
                    return Err(AppError::Provider(e));
                }
                if t.hurry {
                    t.promote();
                    return Ok(true);
                }
                // After the microphone stopped, the user is waiting: try less often.
                if drops > if ending { 2 } else { MAX_DROPS } {
                    if ending && matches!(e.kind, ProviderErrorKind::Closed | ProviderErrorKind::SessionExpired) {
                        // The provider has nothing more to say; what was confirmed is kept.
                        if !t.promote() {
                            host.notice("warning", UNFINISHED);
                        }
                        return Ok(true);
                    }
                    return Err(AppError::Provider(e));
                }
                tracing::info!(
                    "live connection lost ({}), reconnecting and sending the unanswered audio again",
                    e.kind.as_str()
                );
                // The audio is sent again, so the old server-side session must not be continued.
                protocol.forget_resume();
                t.drop_unfinished();
                paused_at = None;
                host.state(if ending { "finishing" } else { "listening" }, LiveStage::Reconnecting, None);
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(200 << drops.min(5))) => {}
                    Some(Control::Cancel) = control_rx.recv() => return Ok(false),
                }
            }
        }
    }
}

/// Audio (in 100 ms frames) the local engine may fall behind by before capture is slowed down and reported.
const LOCAL_QUEUE_FRAMES: usize = 600;

/// Runs an on-device session: recognition happens on its own thread, never on an audio or UI thread.
async fn local_loop<H: Host>(
    host: &H,
    engine: LocalLive,
    audio_rx: &mut mpsc::Receiver<AudioMsg>,
    control_rx: &mut mpsc::Receiver<Control>,
    metrics: &mut LatencyMetrics,
    t: &mut Transcript,
    diag: &mut LiveDiagnostics,
) -> AppResult<bool> {
    diag.enter(LiveStage::LoadingModel);
    host.state("connecting", LiveStage::LoadingModel, None);
    let (tx, rx) = mpsc::channel::<AudioMsg>(LOCAL_QUEUE_FRAMES);
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<LiveEvent>();
    std::thread::Builder::new()
        .name("local-asr".into())
        .spawn(move || engine.run(rx, ev_tx))
        .map_err(|e| AppError::Internal(format!("could not start the local speech engine: {e}")))?;

    // Dropping `tx` (on every return) makes the engine thread stop and release the model.
    let mut tx = Some(tx);
    let mut ready = false;
    let mut waiting: Option<AudioMsg> = None;
    let mut shown_lag = 0u64;
    let mut give_up: Option<tokio::time::Instant> = None;
    loop {
        let queue = tx.clone();
        let reserve = async {
            match &queue {
                Some(q) => q.clone().reserve_owned().await.ok(),
                None => None,
            }
        };
        tokio::select! {
            biased;
            Some(Control::Cancel) = control_rx.recv() => {
                if !host.cancel_types() || !ready {
                    return Ok(false);
                }
                let now = tokio::time::Instant::now();
                give_up = Some(if std::mem::replace(&mut t.hurry, true) { now } else { now + HURRY });
            }
            _ = tokio::time::sleep_until(give_up.unwrap_or_else(tokio::time::Instant::now)), if give_up.is_some() => {
                t.promote();
                return Ok(true);
            }
            ev = ev_rx.recv() => match ev {
                Some(LiveEvent::Ready) => {
                    ready = true;
                    metrics.socket_ready_ms = Some(host.elapsed_ms());
                    diag.setup_confirmed = true;
                    diag.enter(LiveStage::Ready);
                    diag.enter(LiveStage::Streaming);
                    if tx.is_some() {
                        host.state("listening", LiveStage::Streaming, None);
                    }
                    host.listening();
                }
                Some(LiveEvent::Error(e)) => return Err(AppError::Provider(e)),
                Some(LiveEvent::Finished) => return Ok(true),
                Some(other) => handle_event(host, metrics, t, other).await,
                None => return Err(AppError::Provider(ProviderError::new(
                    "local", ProviderErrorKind::Server, "The local speech engine stopped unexpectedly."))),
            },
            msg = audio_rx.recv(), if waiting.is_none() && tx.is_some() => {
                metrics.first_audio_sent_ms.get_or_insert_with(|| host.elapsed_ms());
                waiting = Some(msg.unwrap_or(AudioMsg::End { pending_speech: false }));
            }
            permit = reserve, if waiting.is_some() && tx.is_some() => {
                // No permit: the engine has stopped; its last event says why.
                let Some(permit) = permit else { tx = None; continue };
                let Some(msg) = waiting.take() else { continue };
                let last = matches!(msg, AudioMsg::End { .. });
                permit.send(msg);
                let lag = queue.as_ref().map(|q| (q.max_capacity() - q.capacity()) as u64 * 100).unwrap_or(0);
                if last {
                    tx = None;
                    diag.enter(LiveStage::Closing);
                    host.state("finishing", LiveStage::Closing, (lag >= 1000).then_some(lag));
                } else if ready && lag / 1000 != shown_lag / 1000 {
                    // Say when recognition is behind the speaker, once per second of change.
                    shown_lag = lag;
                    host.state("listening", LiveStage::Streaming, (lag >= 1000).then_some(lag));
                }
            }
        }
    }
}

async fn handle_event<H: Host>(host: &H, metrics: &mut LatencyMetrics, t: &mut Transcript, ev: LiveEvent) {
    match ev {
        LiveEvent::Partial { item_id, text } => {
            let (item_id, text) = t.after_early(item_id, text);
            if !t.on_partial(item_id.clone(), text.clone()) {
                return;
            }
            metrics.first_partial_ms.get_or_insert_with(|| host.elapsed_ms());
            host.partial(&item_id, &text);
        }
        LiveEvent::Committed { item_id } => t.on_committed(item_id),
        LiveEvent::Final { item_id, text } => {
            let early = t.used_early.contains_key(&item_id);
            let (item_id, text) = t.after_early(item_id, text);
            if early && text.is_empty() {
                t.partials.remove(&item_id);
                return;
            }
            if !t.on_final(item_id, text) {
                return;
            }
            metrics.first_final_ms.get_or_insert_with(|| host.elapsed_ms());
            host.flush(t, false).await;
        }
        LiveEvent::Language(code) => {
            if !t.languages.contains(&code) {
                t.languages.push(code);
            }
        }
        LiveEvent::Warning(w) => host.notice("warning", &w),
        LiveEvent::Ready | LiveEvent::GoAway | LiveEvent::Finished | LiveEvent::Error(_) => {}
    }
}

/// Appends finalized utterances (in commit order) to the session text and, in live mode,
/// inserts them. Stops at the first item whose final text has not arrived yet.
/// Finals are shown (app, widget snapshot) in the same order as they are typed, not in arrival order: a provider
/// may finish a later utterance first.
///
/// Phrases that are still being corrected stay in `t.outgoing`, unless `t.as_is` is set.
async fn flush_inserts(app: &AppHandle, ctx: &SessionCtx, t: &mut Transcript, finishing: bool) {
    type_ready(app, ctx, t, finishing).await;
    if t.out_text.len() > t.counted_len {
        // The newest words are enough to see the languages while the session runs; at its end all of them are read.
        let newest: Vec<char> = t.full_text.chars().rev().take(1500).collect();
        let languages = languages_of(ctx, t, &newest.into_iter().rev().collect::<String>());
        count(app, ctx, t, &languages);
    }
}

/// Those the provider named, then any other found in the words: it does not name one for every phrase.
fn languages_of(ctx: &SessionCtx, t: &Transcript, text: &str) -> Vec<String> {
    let found = crate::language::detect(text, &ctx.expected);
    let reported: Vec<String> = t.languages.iter().map(|l| crate::language::short(l)).collect();
    confirmed_languages(&reported, found)
}

/// The languages of a session. The words themselves decide: Gemini names a language for every phrase, and for Hindi it
/// also names Urdu, Italian or Sinhala, which sound similar to it. A language only the provider named is left out;
/// when the text is too short to tell, only the provider's first language is used.
fn confirmed_languages(reported: &[String], found: Vec<String>) -> Vec<String> {
    if found.is_empty() {
        return reported.iter().take(1).filter(|l| !l.is_empty()).cloned().collect();
    }
    let mut languages: Vec<String> = Vec::new();
    for l in found {
        if !l.is_empty() && !languages.contains(&l) {
            languages.push(l);
        }
    }
    languages
}

/// Brings the statistics of this session up to date.
fn count(app: &AppHandle, ctx: &SessionCtx, t: &mut Transcript, languages: &[String]) {
    t.counted_len = t.out_text.len();
    let so_far = usage::Entry {
        source: "dictation",
        provider: &ctx.provider,
        languages,
        words: usage::word_count(&t.out_text),
        duration_ms: ctx.started.elapsed().as_millis() as i64,
        translated: ctx.writing().style.translate.is_some(),
    };
    match t.counted.update(&app.state::<AppState>().db, &so_far, &t.apps) {
        Ok(()) => events::emit_visible(app, events::USAGE_CHANGED, ()),
        Err(e) => tracing::warn!("statistics not saved: {e}"),
    }
}

async fn type_ready(app: &AppHandle, ctx: &SessionCtx, t: &mut Transcript, finishing: bool) {
    // What was written last, as the reader sees it; what was recognised, while phrases are still being worked on.
    let mut before = if t.outgoing.is_empty() { t.out_text.clone() } else { t.full_text.clone() };
    let ready = t.take_ready(finishing);
    // The sound belongs to one phrase only.
    let mut sound = t.sound.take().filter(|_| ready.len() == 1);
    let mut hearing = if ready.is_empty() { None } else { t.hearing.take() };
    if !ready.is_empty() {
        let Writing { style, smart, .. } = ctx.current_writing(app);
        for (item_id, piece) in ready {
            app.state::<AppState>().dictation.words_arrived();
            let heard = style.learned.apply(piece.trim());
            let formatting = smart.as_ref().and_then(|s| s.start(&before, &heard, sound.take(), hearing.take()));
            let goes_on = continues(&before, &heard);
            before.push_str(&piece);
            t.outgoing.push_back(Outgoing { item_id, text: style.on_this_pc(&heard), goes_on, formatting });
        }
    }
    while let Some(r) = t.next_out(t.as_is) {
        show_final(app, ctx, &r);
        if ctx.mode == "live" {
            t.queue_typing(&r);
        }
    }
    if t.untyped.is_empty() || (ctx.hold && !finishing) {
        return;
    }
    // Each try waits about 1.5 s for the shortcut keys to be released.
    for _ in 0..if finishing { 4 } else { 1 } {
        let text = std::mem::take(&mut t.untyped);
        let goes_on = std::mem::take(&mut t.untyped_goes_on);
        let goes_on = goes_on.then(|| t.typed_at.map_or(Goes::Unknown, Goes::After));
        insert_with_policy(app, ctx, t, text, goes_on).await;
        if t.untyped.is_empty() {
            return;
        }
    }
    if finishing {
        t.insertion_failed = true;
    }
}

/// The end of a session: types every phrase as soon as it is corrected, and the rest as it was recognised when the time is
/// up or the user cancels again.
async fn finish_phrases(app: &AppHandle, ctx: &SessionCtx, t: &mut Transcript, control: &mut mpsc::Receiver<Control>) {
    let limit = tokio::time::Instant::now() + if t.hurry { HURRY_WRITING } else { LAST_WRITING };
    loop {
        flush_inserts(app, ctx, t, true).await;
        if t.outgoing.is_empty() {
            return;
        }
        let in_time = tokio::select! {
            _ = t.formatted() => true,
            _ = tokio::time::sleep_until(limit) => false,
            Some(Control::Cancel) = control.recv() => false,
        };
        t.as_is |= !in_time;
    }
}

/// Builds the live adapter for a cloud provider from the current settings.
fn build_protocol(settings: &AppSettings, provider: &str, key: String) -> AppResult<Box<dyn LiveProtocol>> {
    let opts = TranscriptionOptions::new(&settings.voice.language, settings.voice.vocabulary.clone());
    let model = settings.ai.model_for(provider, "live").to_string();
    if model.is_empty() {
        return Err(AppError::Validation("Set a live transcription model under AI Providers.".into()));
    }
    Ok(match provider {
        "openai" => Box::new(OpenAiLive::new(key, model, &opts, settings.ai.openai_live_delay.clone())),
        "gemini" => Box::new(GeminiLive::new(key, model, &opts)),
        "qwen" => Box::new(QwenLive::new(key, model, &opts, &settings.ai.qwen_region)),
        _ => return Err(AppError::Validation("This provider has no live transcription.".into())),
    })
}

/// Opens a live session, waits for the confirmation and closes it. Sends no audio.
pub async fn test_session(app: &AppHandle, provider: &str) -> AppResult<LiveDiagnostics> {
    let state = app.state::<AppState>();
    if state.dictation.is_active() {
        return Err(AppError::Busy("Stop voice typing before testing a live session.".into()));
    }
    let secret = SecretProvider::parse(provider)?;
    let mut protocol = build_protocol(&state.settings(), provider, security::require_key(secret)?)?;
    let mut diag = LiveDiagnostics::new(provider, protocol.model(), "session test (no audio)", protocol.sample_rate());
    let result = match session::open(protocol.as_mut(), Timeouts::default(), &mut diag, &|_| {}).await {
        Ok((mut ws, _)) => {
            diag.enter(LiveStage::Closing);
            let _ = tokio::time::timeout(Duration::from_secs(2), ws.close(None)).await;
            diag.enter(LiveStage::Completed);
            Ok(())
        }
        Err(e) => {
            diag.fail(e.kind.as_str(), &e.message);
            Err(AppError::Provider(e))
        }
    };
    remember_outcome(&state, &diag, false);
    result.map(|_| diag)
}

/// Keeps the diagnostics for "Copy diagnostics" and records which levels this session proved.
fn remember_outcome(state: &AppState, diag: &LiveDiagnostics, got_text: bool) {
    if diag.provider != "local" {
        if let Err(e) = provider_tests::record_live(&state.db, diag, got_text) {
            tracing::warn!("could not store the live session status: {e}");
        }
    }
    if let Ok(mut d) = state.dictation.last_diagnostics.lock() {
        *d = Some(diag.clone());
    }
}

/// Types `text`, or puts it back into `t.untyped` when shortcut keys are still held.
async fn insert_with_policy(
    app: &AppHandle,
    ctx: &SessionCtx,
    t: &mut Transcript,
    text: String,
    goes_on: Option<Goes>,
) {
    let original = ctx.target;
    let policy = ctx.target_policy.clone();
    let retry = text.clone();
    let res = tauri::async_runtime::spawn_blocking(move || -> AppResult<(InsertOutcome, Option<String>)> {
        let typed = |into: Option<WindowTarget>| {
            let outcome = insertion::insert_text(into, &text, goes_on)?;
            let done = matches!(outcome, InsertOutcome::Inserted(_));
            Ok((outcome, into.filter(|_| done).and_then(insertion::app_name)))
        };
        let start = original.filter(|w| insertion::is_valid(*w) && !insertion::belongs_to_current_process(*w));
        let current = insertion::foreground();
        let focus = match current {
            None => Focus::None,
            Some(c) if Some(c) == start => Focus::Start,
            Some(c) if insertion::belongs_to_current_process(c) => Focus::Voiscrption,
            Some(_) => Focus::Other,
        };
        match insertion::destination(start.is_some(), focus, &policy) {
            Destination::Focused => typed(current),
            Destination::BackToStart => {
                if let Some(s) = start {
                    insertion::focus(s);
                    std::thread::sleep(Duration::from_millis(120));
                }
                typed(start)
            }
            Destination::KeepHere => Ok((InsertOutcome::NoTarget, None)),
        }
    })
    .await;
    let res = res.map(|r| {
        r.map(|(outcome, name)| {
            if let Some(name) = name {
                *t.apps.entry(name).or_default() += usage::word_count(&retry);
            }
            outcome
        })
    });
    let tail = if ctx.clipboard_fallback {
        "Your words will be copied when you stop, so you can paste them."
    } else {
        "The text is kept in Voiscription."
    };
    match res {
        Ok(Ok(InsertOutcome::Inserted(stamp))) => {
            t.inserted_any = true;
            t.typed_at = Some(stamp);
        }
        Ok(Ok(InsertOutcome::KeysHeld)) => {
            t.untyped.insert_str(0, &retry);
            t.untyped_goes_on = goes_on.is_some();
        }
        Ok(Ok(InsertOutcome::SkippedPassword)) => {
            notice(app, "warning", "Text was not typed because a password field has focus. It is kept in Voiscription.")
        }
        Ok(Ok(InsertOutcome::Elevated)) => {
            if !t.insertion_failed {
                t.insertion_failed = true;
                notice(
                    app,
                    "warning",
                    format!(
                        "This app runs as administrator. To type into it, turn on \"Type into administrator apps\" in Settings. {tail}"
                    ),
                );
            }
        }
        Ok(Ok(InsertOutcome::FocusChanged | InsertOutcome::NoTarget)) => {
            // On Android the words are copied at the end instead (copy_on_phone), so no notice here.
            if !t.preview_notice_sent && !cfg!(target_os = "android") {
                t.preview_notice_sent = true;
                let msg = if ctx.target_policy == "current" {
                    "These words are shown here only. Click into a text box in another app and the next words are typed there."
                } else {
                    "These words are shown here only, because text is typed only into the app where you started."
                };
                notice(app, "info", msg);
            }
        }
        Ok(Err(e)) => {
            tracing::warn!("text insertion failed: {}", e.kind());
            if !t.insertion_failed {
                t.insertion_failed = true;
                notice(app, "warning", format!("{e} {tail}"));
            }
        }
        Err(_) => t.insertion_failed = true,
    }
}

fn show_final(app: &AppHandle, ctx: &SessionCtx, r: &Ready) {
    let payload = TextPayload { session_id: &ctx.session_id, item_id: &r.item_id, text: &r.text, goes_on: r.goes_on };
    emit(app, events::TRANSCRIPTION_FINAL, payload);
    app.state::<AppState>().dictation.update_snapshot(|s| s.apply_final(&r.text, r.goes_on));
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ending {
    Finished,
    Cancelled,
    Failed,
}

/// Whether the session text is copied to the clipboard at the end. Only with the explicit fallback setting, never
/// after a cancel, and only when words were not delivered: typing failed, or an error ended an on-stop session
/// (nothing typed) or a live session with finals still waiting to be typed. Preview mode never types, so never copies.
fn clipboard_at_end(
    ending: Ending,
    mode: &str,
    insertion_failed: bool,
    untyped_finals: bool,
    fallback: bool,
    has_text: bool,
) -> bool {
    if !fallback || !has_text || ending == Ending::Cancelled {
        return false;
    }
    insertion_failed || (ending == Ending::Failed && (mode == "onStop" || (mode == "live" && untyped_finals)))
}

/// Clipboard fallback (explicit setting): copies the whole session text once at the end.
fn copy_to_clipboard(app: &AppHandle, text: &str) {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    match app.clipboard().write_text(text.to_string()) {
        Ok(()) => notice(
            app,
            "info",
            "The dictated text could not be typed, so it was copied to the clipboard. Paste it with Ctrl+V.",
        ),
        Err(_) => notice(app, "error", "Typing and clipboard copy both failed; the text is kept in Voiscription."),
    }
}

/// Android, when no text box could be written into: the session text goes to the clipboard, with a short message over
/// whatever app is on the screen.
fn copy_on_phone(app: &AppHandle, text: &str) {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    if app.clipboard().write_text(text.to_string()).is_ok() {
        crate::phone::toast(if crate::phone::copies_by_choice() {
            "Copied. Hold the text box and tap Paste."
        } else {
            "Copied, because the Voiscription keyboard was not open in a text box. Hold the text box and tap Paste."
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_written_text_decides_the_languages_not_the_provider_guesses() {
        let said = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Hindi speech: Gemini also named Urdu, Italian and Sinhala; the text shows Hindi and English only.
        assert_eq!(
            confirmed_languages(&said(&["hi", "ur", "it", "si", "en"]), said(&["hi", "en"])),
            said(&["hi", "en"])
        );
        // A text too short to tell: the provider's first language, not every guess.
        assert_eq!(confirmed_languages(&said(&["ur", "it"]), Vec::new()), said(&["ur"]));
        assert!(confirmed_languages(&[], Vec::new()).is_empty());
    }

    fn payload(state: &'static str) -> DictationStatePayload {
        DictationStatePayload {
            session_id: "s".into(),
            state,
            stage: LiveStage::Idle,
            lag_ms: None,
            provider: "openai".into(),
            mode: "live".into(),
            text: None,
            error: None,
            device: None,
        }
    }

    #[test]
    fn snapshot_follows_a_session_and_resets_on_the_next() {
        let mut s = DictationSnapshot::default();
        s.apply_state(&payload("connecting"));
        assert!(s.started_at_ms.is_none(), "connecting is not listening: the timer has not started");
        s.apply_state(&payload("listening"));
        let started = s.started_at_ms;
        assert!(started.is_some());
        s.apply_state(&payload("listening"));
        assert_eq!(s.started_at_ms, started, "a reconnect does not restart the timer");
        s.apply_partial("hel");
        s.apply_final("Hello.", false);
        s.apply_partial("wor");
        s.apply_final("World.", false);
        assert_eq!(s.final_text, "Hello. World.");
        s.apply_final("and goes on.", true);
        assert_eq!(s.final_text, "Hello. World and goes on.");
        assert_eq!(s.partial, "");
        s.apply_partial("pending");
        s.apply_state(&payload("idle"));
        assert_eq!(s.partial, "", "a finished session shows no unconfirmed words");
        assert_eq!(s.state.as_ref().unwrap().state, "idle");
        s.apply_state(&DictationStatePayload { session_id: "next".into(), ..payload("connecting") });
        assert_eq!(s.final_text, "", "a new session starts empty");
        assert!(s.started_at_ms.is_none());
    }

    #[test]
    fn snapshot_keeps_only_a_bounded_tail() {
        let mut s = DictationSnapshot::default();
        for _ in 0..100 {
            s.apply_final("ééééé wörds", false);
        }
        assert_eq!(s.final_text.chars().count(), SNAPSHOT_TAIL_CHARS);
        assert!(s.final_text.ends_with("wörds"));
        s.apply_final("   ", false);
        assert!(s.final_text.ends_with("wörds"), "blank finals are ignored");
    }

    /// Host that records what the session loops report.
    #[derive(Default)]
    struct TestHost {
        log: Mutex<Vec<String>>,
        typed: Mutex<Vec<String>>,
        throw_away: bool,
    }
    impl TestHost {
        fn has(&self, s: &str) -> bool {
            self.log.lock().unwrap().iter().any(|l| l.contains(s))
        }
        fn typed(&self) -> String {
            self.typed.lock().unwrap().concat()
        }
    }
    impl Host for TestHost {
        fn state(&self, state: &'static str, stage: LiveStage, lag: Option<u64>) {
            self.log.lock().unwrap().push(format!("{state}/{stage:?}/{lag:?}"));
        }
        fn notice(&self, level: &'static str, m: &str) {
            self.log.lock().unwrap().push(format!("{level}: {m}"));
        }
        fn partial(&self, _: &str, text: &str) {
            self.log.lock().unwrap().push(format!("partial {text}"));
        }
        fn listening(&self) {}
        fn cancel_types(&self) -> bool {
            !self.throw_away
        }
        fn elapsed_ms(&self) -> u64 {
            1
        }
        async fn flush(&self, t: &mut Transcript, finishing: bool) {
            let pieces: Vec<String> = t.take_ready(finishing).into_iter().map(|(_, p)| p).collect();
            self.typed.lock().unwrap().extend(pieces);
        }
    }

    use crate::transcription::session::tests::{bind, gemini, Redirect};
    use tokio::net::TcpListener;

    type Server = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

    fn bin(s: &str) -> Message {
        Message::Binary(s.as_bytes().to_vec().into())
    }
    fn fin(s: &str) -> Message {
        bin(&format!(r#"{{"serverContent":{{"inputTranscription":{{"text":"{s}"}}}}}}"#))
    }
    fn interim(s: &str) -> Message {
        bin(&format!(r#"{{"serverContent":{{"interimInputTranscription":{{"text":"{s}"}}}}}}"#))
    }
    fn timeouts() -> Timeouts {
        Timeouts { connect: Duration::from_secs(3), setup: Duration::from_millis(600) }
    }

    /// Accepts a connection, checks that the setup comes first, confirms it and returns the setup text.
    async fn accept(l: &TcpListener) -> (Server, String) {
        let mut ws = tokio_tungstenite::accept_async(l.accept().await.unwrap().0).await.unwrap();
        let setup = ws.next().await.unwrap().unwrap().into_text().unwrap().to_string();
        assert!(setup.contains("\"setup\""));
        ws.send(bin(r#"{"setupComplete":{}}"#)).await.unwrap();
        (ws, setup)
    }
    /// Reads client messages until one contains `needle`; returns how many audio frames came before it.
    async fn read_until(ws: &mut Server, needle: &str) -> usize {
        let mut audio = 0;
        while let Some(Ok(m)) = ws.next().await {
            let m = m.into_text().unwrap().to_string();
            if m.contains(needle) {
                return audio;
            }
            audio += usize::from(m.contains("audio/pcm"));
        }
        panic!("client left before sending {needle}");
    }

    async fn run_gemini(
        url: String,
        host: &TestHost,
        mut audio: mpsc::Receiver<AudioMsg>,
        mut control: mpsc::Receiver<Control>,
    ) -> (AppResult<bool>, Transcript, LiveDiagnostics) {
        let mut p = gemini(&url);
        let mut t = Transcript::new();
        let mut d = LiveDiagnostics::new("gemini", "m", "dictation", 16_000);
        let mut m = LatencyMetrics::default();
        let r = session_loop(host, &mut p, &mut audio, &mut control, &mut m, &mut t, &mut d, timeouts()).await;
        (r, t, d)
    }

    #[tokio::test]
    async fn a_binary_gemini_session_types_each_final_once() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(50);
        let (_c, crx) = mpsc::channel(1);
        for _ in 0..5 {
            tx.try_send(AudioMsg::Pcm(vec![0; 3200])).unwrap();
        }
        tx.try_send(AudioMsg::End { pending_speech: true }).unwrap();
        let server = tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            assert_eq!(read_until(&mut ws, "activityEnd").await, 5);
            // The last words arrive only after the microphone stopped: they must still be kept.
            tokio::time::sleep(Duration::from_millis(600)).await;
            ws.send(interim("hello wor")).await.unwrap();
            ws.send(fin("Hello world.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
        });
        let host = TestHost::default();
        let (r, t, d) = run_gemini(url, &host, rx, crx).await;
        assert!(r.unwrap());
        assert_eq!(host.typed(), "Hello world.");
        assert_eq!(t.finals_received, 1);
        assert!(d.setup_confirmed && d.binary_frames >= 3);
        assert!(host.has("connecting/AwaitingSetupComplete") && host.has("listening/Streaming"));
        assert!(host.has("finishing/Closing") && host.has("partial hello wor"));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn go_away_moves_to_a_new_connection_without_losing_audio() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(200);
        let (_c, crx) = mpsc::channel(1);
        let server = tokio::spawn(async move {
            let (mut ws, setup) = accept(&l).await;
            assert!(!setup.contains("handle"));
            ws.send(bin(r#"{"sessionResumptionUpdate":{"newHandle":"h-1","resumable":true}}"#)).await.unwrap();
            ws.send(interim("first sen")).await.unwrap();
            ws.send(bin(r#"{"goAway":{"timeLeft":"50s"}}"#)).await.unwrap();
            let before = read_until(&mut ws, "activityEnd").await;
            ws.send(fin("First sentence.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
            // A refused handle: the client must try again without it.
            let mut ws = tokio_tungstenite::accept_async(l.accept().await.unwrap().0).await.unwrap();
            let setup = ws.next().await.unwrap().unwrap().into_text().unwrap().to_string();
            assert!(setup.contains("h-1"), "the stored handle is used first");
            ws.send(bin(r#"{"error":{"message":"handle expired"}}"#)).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
            let (mut ws, setup) = accept(&l).await;
            assert!(!setup.contains("h-1"));
            let after = read_until(&mut ws, "activityEnd").await;
            ws.send(fin("Second sentence.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
            before + after
        });
        let feeder = tokio::spawn(async move {
            for _ in 0..60 {
                tx.send(AudioMsg::Pcm(vec![0; 320])).await.unwrap();
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
            tx.send(AudioMsg::End { pending_speech: true }).await.unwrap();
        });
        let host = TestHost::default();
        let (r, _, d) = run_gemini(url, &host, rx, crx).await;
        assert!(r.unwrap());
        assert_eq!(host.typed(), "First sentence. Second sentence.");
        assert_eq!(server.await.unwrap(), 60, "every captured frame reached one of the connections");
        assert_eq!(d.reconnects, 1);
        assert!(host.has("listening/Reconnecting"));
        feeder.await.unwrap();
    }

    #[tokio::test]
    async fn a_failure_keeps_confirmed_text_and_the_reason() {
        use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};
        let (l, url) = bind().await;
        let (_tx, rx) = mpsc::channel(5);
        let (_c, crx) = mpsc::channel(1);
        tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            ws.send(fin("Kept.")).await.unwrap();
            let f = CloseFrame { code: CloseCode::Error, reason: "You exceeded your current quota".into() };
            ws.close(Some(f)).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
        });
        let host = TestHost::default();
        let (r, t, d) = run_gemini(url, &host, rx, crx).await;
        assert!(matches!(r, Err(AppError::Provider(e)) if e.kind == ProviderErrorKind::Quota));
        assert_eq!(t.full_text, "Kept.");
        assert_eq!(d.close_code, Some(1011));
    }

    fn loud() -> AudioMsg {
        AudioMsg::Pcm((0..1600).flat_map(|i| (if i % 40 < 20 { 6000i16 } else { -6000 }).to_le_bytes()).collect())
    }
    fn quiet() -> AudioMsg {
        AudioMsg::Pcm(vec![0; 3200])
    }
    async fn close_busy(ws: &mut Server) {
        use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};
        let reason = "This model is currently experiencing high demand. Please try again later.";
        let _ = ws.close(Some(CloseFrame { code: CloseCode::Error, reason: reason.into() })).await;
        while let Some(Ok(_)) = ws.next().await {}
    }

    /// Hold to talk: a short phrase is over before Gemini answers, and its text takes seconds to arrive.
    #[tokio::test]
    async fn a_short_phrase_waits_for_its_late_text() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(50);
        let (_c, crx) = mpsc::channel(1);
        for m in [quiet(), loud(), loud(), loud(), loud(), quiet()] {
            tx.try_send(m).unwrap();
        }
        tx.try_send(AudioMsg::End { pending_speech: true }).unwrap();
        tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            read_until(&mut ws, "activityEnd").await;
            tokio::time::sleep(Duration::from_millis(3000)).await;
            ws.send(fin("Short phrase.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
        });
        let host = TestHost::default();
        let (r, _, _) = run_gemini(url, &host, rx, crx).await;
        assert!(r.unwrap());
        assert_eq!(host.typed(), "Short phrase.");
    }

    /// The connection stays open but the provider says nothing while somebody speaks (the log showed first words after 13 s):
    /// after HEARD_LIMIT the connection is renewed and the sound is sent again, so the text does not wait for the next words.
    #[tokio::test]
    async fn a_silent_connection_during_speech_is_renewed_and_gets_the_sound_again() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(50);
        let (_c, crx) = mpsc::channel(1);
        let server = tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            let began = tokio::time::Instant::now();
            // Takes the sound and never answers, until the client gives up on this connection.
            while let Some(Ok(_)) = ws.next().await {}
            let silent_for = began.elapsed();
            let (mut ws, _) = accept(&l).await;
            let audio = read_until(&mut ws, "activityEnd").await;
            ws.send(fin("Hello there.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
            (silent_for, audio)
        });
        let feeder = tokio::spawn(async move {
            for _ in 0..4 {
                tx.send(loud()).await.unwrap();
            }
            tokio::time::sleep(HEARD_LIMIT + Duration::from_millis(2500)).await;
            tx.send(AudioMsg::End { pending_speech: true }).await.unwrap();
        });
        let host = TestHost::default();
        let (r, _, d) = run_gemini(url, &host, rx, crx).await;
        assert!(r.unwrap());
        assert_eq!(host.typed(), "Hello there.");
        assert_eq!(d.reconnects, 1);
        let (silent_for, audio) = server.await.unwrap();
        assert!(
            silent_for >= HEARD_LIMIT - Duration::from_secs(1) && silent_for < HEARD_LIMIT + Duration::from_secs(3),
            "{silent_for:?}"
        );
        assert!(audio >= 4, "the unanswered sound is sent again: {audio} frames");
        feeder.await.unwrap();
    }

    #[tokio::test]
    async fn an_overloaded_provider_is_reconnected_and_gets_the_unanswered_audio_again() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(50);
        let (_c, crx) = mpsc::channel(1);
        let server = tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            ws.send(bin(r#"{"sessionResumptionUpdate":{"newHandle":"h-1","resumable":true}}"#)).await.unwrap();
            for _ in 0..4 {
                ws.next().await.unwrap().unwrap();
            }
            ws.send(fin("First.")).await.unwrap();
            for _ in 0..3 {
                ws.next().await.unwrap().unwrap();
            }
            ws.send(interim("sec")).await.unwrap();
            close_busy(&mut ws).await;
            // Busy again right after the setup.
            let (mut ws, setup) = accept(&l).await;
            assert!(!setup.contains("h-1"), "audio is sent again, so the old session is not continued");
            close_busy(&mut ws).await;
            let (mut ws, _) = accept(&l).await;
            let frames = read_until(&mut ws, "activityEnd").await;
            ws.send(fin("Second.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
            frames
        });
        let feeder = tokio::spawn(async move {
            for _ in 0..4 {
                tx.send(loud()).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
            for _ in 0..3 {
                tx.send(loud()).await.unwrap();
            }
            tokio::time::sleep(Duration::from_millis(1500)).await;
            tx.send(AudioMsg::End { pending_speech: true }).await.unwrap();
        });
        let host = TestHost::default();
        let (r, t, d) = run_gemini(url, &host, rx, crx).await;
        assert!(r.unwrap(), "the dictation survives both failures");
        assert_eq!(host.typed(), "First. Second.");
        assert_eq!(server.await.unwrap(), 3, "only the audio without text is sent again");
        assert_eq!((t.finals_received, d.reconnects), (2, 2));
        assert!(host.has("listening/Reconnecting"));
        feeder.await.unwrap();
    }

    #[tokio::test]
    async fn a_provider_that_stays_overloaded_ends_the_session_with_its_reason() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(50);
        let (_c, crx) = mpsc::channel(1);
        for m in [loud(), loud(), loud(), AudioMsg::End { pending_speech: true }] {
            tx.try_send(m).unwrap();
        }
        let server = tokio::spawn(async move {
            let mut n = 0;
            while let Ok((mut ws, _)) = tokio::time::timeout(Duration::from_secs(4), accept(&l)).await {
                n += 1;
                close_busy(&mut ws).await;
            }
            n
        });
        let host = TestHost::default();
        let (r, _, _) = run_gemini(url, &host, rx, crx).await;
        let Err(AppError::Provider(e)) = r else { panic!("must fail") };
        assert_eq!(e.kind, ProviderErrorKind::Server);
        assert!(e.message.contains("high demand"));
        assert_eq!(server.await.unwrap(), 3, "the number of tries is limited");
    }

    #[test]
    fn unanswered_audio_is_tracked_per_phrase() {
        let push = |r: &mut Replay, m: AudioMsg, n: usize| {
            for _ in 0..n {
                if let AudioMsg::Pcm(b) = &m {
                    r.audio(b);
                }
            }
        };
        let mut r = Replay::new(16_000, 100);
        push(&mut r, quiet(), 20);
        assert!(!r.has_speech(), "silence is not speech");
        push(&mut r, loud(), 10);
        push(&mut r, quiet(), 6);
        push(&mut r, loud(), 4);
        // The sound for the second listening: the phrase with a little before it, without the long silence.
        assert_eq!(r.phrase().len(), (5 + 10 + 6) * 3200);
        r.settled(false);
        assert_eq!(r.sent.len(), 4, "what follows the pause belongs to the next phrase");
        assert!(r.has_speech());
        r.settled(false);
        assert!(r.sent.is_empty() && r.bytes == 0);

        // Client commits: one final settles one committed phrase.
        push(&mut r, loud(), 3);
        r.sent.push_back(Sent::Commit);
        push(&mut r, loud(), 2);
        r.settled(true);
        assert_eq!(r.sent.len(), 2);

        // Where the end of a phrase was announced, the next one begins, even if it has ended too by now.
        let mut r = Replay::new(16_000, 100);
        r.sent.push_back(Sent::Commit);
        push(&mut r, loud(), 10);
        push(&mut r, quiet(), 8);
        r.sent.push_back(Sent::Commit);
        let at_the_pause = r.phrase();
        push(&mut r, quiet(), 3);
        push(&mut r, loud(), 5);
        push(&mut r, quiet(), 8);
        r.sent.push_back(Sent::Commit);
        assert_eq!(r.phrase(), at_the_pause, "the early second hearing had the same sound");
        assert_eq!(at_the_pause.len(), 18 * 3200);
        r.settled(false);
        assert_eq!(r.phrase().len(), (3 + 5 + 8) * 3200);
        r.settled(false);
        assert!(r.sent.is_empty());

        push(&mut r, loud(), 2000);
        assert!(r.bytes <= 16_000 * 2 * REPLAY_SECS, "memory is bounded");
    }

    /// The server loses sound that comes while it finishes a phrase, so the next one waits here.
    #[tokio::test]
    async fn the_next_phrase_waits_until_the_last_one_is_finished() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(200);
        let (_c, crx) = mpsc::channel(1);
        let server = tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            assert_eq!(read_until(&mut ws, "activityStart").await, 0, "a phrase is opened before any sound");
            assert_eq!(read_until(&mut ws, "activityEnd").await, 5);
            let early = tokio::time::timeout(Duration::from_millis(400), ws.next()).await;
            assert!(early.is_err(), "nothing is sent before the phrase is finished");
            ws.send(fin("First.")).await.unwrap();
            assert_eq!(read_until(&mut ws, "activityStart").await, 0);
            assert_eq!(read_until(&mut ws, "activityEnd").await, 4, "and nothing is lost");
            ws.send(fin("Second.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
        });
        for _ in 0..5 {
            tx.try_send(loud()).unwrap();
        }
        tx.try_send(AudioMsg::Commit).unwrap();
        for _ in 0..4 {
            tx.try_send(loud()).unwrap();
        }
        tx.try_send(AudioMsg::End { pending_speech: true }).unwrap();
        let host = TestHost::default();
        let (r, _, _) = run_gemini(url, &host, rx, crx).await;
        assert!(r.unwrap());
        assert_eq!(host.typed(), "First. Second.");
        server.await.unwrap();
    }

    /// Gemini can take many seconds to close a phrase by itself; after a pause the words must not wait for that.
    #[tokio::test]
    async fn after_a_pause_the_words_are_used_even_when_the_final_text_is_late() {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(50);
        let (_c, crx) = mpsc::channel(1);
        let server = tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            read_until(&mut ws, "activityEnd").await;
            // The first phrase is finalized at once, as documented.
            ws.send(interim("first phra")).await.unwrap();
            ws.send(fin("First phrase.")).await.unwrap();
            read_until(&mut ws, "activityEnd").await;
            ws.send(interim("second phrase is not here")).await.unwrap();
            // Silence from the server; then the text of the old and the new words together.
            tokio::time::sleep(Duration::from_millis(2500)).await;
            ws.send(interim("second phrase is now here and then")).await.unwrap();
            ws.send(fin("Second phrase is now here, and then more.")).await.unwrap();
            ws.send(fin("Third.")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
        });
        let host = Arc::new(TestHost::default());
        let watching = host.clone();
        let feeder = tokio::spawn(async move {
            for m in [loud(), loud(), loud(), AudioMsg::Commit, loud(), loud(), loud(), AudioMsg::Commit] {
                tx.send(m).await.unwrap();
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
            tokio::time::sleep(Duration::from_millis(2000)).await;
            let early = watching.typed();
            tokio::time::sleep(Duration::from_millis(1200)).await;
            tx.send(AudioMsg::End { pending_speech: true }).await.unwrap();
            early
        });
        let (r, _, _) = run_gemini(url, &host, rx, crx).await;
        assert!(r.unwrap());
        assert_eq!(feeder.await.unwrap(), "First phrase. second phrase is not here", "typed without the final text");
        assert_eq!(host.typed(), "First phrase. second phrase is not here and then more. Third.", "nothing twice");
        assert!(!host.has("warning"));
        server.await.unwrap();
    }

    async fn cancelled(host: &TestHost) -> (bool, Duration) {
        let (l, url) = bind().await;
        let (tx, rx) = mpsc::channel(50);
        let (c, crx) = mpsc::channel(1);
        tokio::spawn(async move {
            let (mut ws, _) = accept(&l).await;
            ws.send(fin("Confirmed.")).await.unwrap();
            ws.send(interim("not confirmed yet")).await.unwrap();
            while let Some(Ok(_)) = ws.next().await {}
        });
        let (started, stopper) = (Arc::new(Mutex::new(Instant::now())), tx.clone());
        let at = started.clone();
        tokio::spawn(async move {
            for _ in 0..5 {
                let _ = tx.send(loud()).await;
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
            *at.lock().unwrap() = Instant::now();
            c.send(Control::Cancel).await.unwrap();
            let _ = stopper.send(AudioMsg::End { pending_speech: true }).await;
        });
        let (r, _, _) = run_gemini(url, host, rx, crx).await;
        let took = started.lock().unwrap().elapsed();
        (r.unwrap(), took)
    }

    #[tokio::test]
    async fn cancelling_types_the_words_recognised_so_far() {
        let host = TestHost::default();
        let (finished, took) = cancelled(&host).await;
        host.flush(&mut Transcript::new(), true).await;
        assert!(finished && took < Duration::from_millis(2600), "{took:?}");
        assert!(host.has("finishing/Closing"));
        let host = TestHost { throw_away: true, ..Default::default() };
        let (finished, took) = cancelled(&host).await;
        assert!(!finished && took < Duration::from_millis(500), "the old behaviour can be chosen");
    }

    #[test]
    fn unconfirmed_words_are_used_once() {
        let mut t = Transcript::new();
        t.on_partial(id("g0"), "hello wor".into());
        assert!(t.promote());
        assert_eq!(ready(&mut t, true), vec!["hello wor".to_string()]);
        assert!(!t.promote(), "nothing is left");
        // The provider goes on with the same item.
        assert_eq!(t.after_early(id("g0"), "Hello world and".into()), (id("g0~1"), "and".into()));
        t.on_partial(id("g0~1"), "and you".into());
        assert!(t.promote());
        assert_eq!(t.after_early(id("g0"), "Hello world and you.".into()), (id("g0~2"), String::new()));
        assert_eq!(t.after_early(id("g1"), "New.".into()), (id("g1"), "New.".into()));
    }

    #[tokio::test]
    async fn cancel_during_the_handshake_ends_the_session() {
        let (l, url) = bind().await;
        let (_tx, rx) = mpsc::channel(5);
        let (c, crx) = mpsc::channel(1);
        tokio::spawn(async move {
            let _ws = tokio_tungstenite::accept_async(l.accept().await.unwrap().0).await.unwrap();
            let _ = c.send(Control::Cancel).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let host = TestHost::default();
        let (r, _, d) = run_gemini(url, &host, rx, crx).await;
        assert!(!r.unwrap());
        assert!(!d.setup_confirmed);
        assert!(!host.has("listening"), "the timer and the Listening state never start");
    }

    #[tokio::test]
    async fn a_qwen_task_streams_binary_audio_and_ends_on_task_finished() {
        let (l, url) = bind().await;
        let (tx, mut rx) = mpsc::channel(50);
        let (_c, mut crx) = mpsc::channel(1);
        for _ in 0..4 {
            tx.try_send(AudioMsg::Pcm(vec![7; 3200])).unwrap();
        }
        tx.try_send(AudioMsg::End { pending_speech: true }).unwrap();
        let server = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(l.accept().await.unwrap().0).await.unwrap();
            let run = ws.next().await.unwrap().unwrap().into_text().unwrap().to_string();
            assert!(run.contains("run-task"));
            ws.send(Message::Text(r#"{"header":{"event":"task-started"},"payload":{}}"#.into())).await.unwrap();
            let sentence = |text: &str, end: bool| {
                Message::Text(
                    format!(
                        r#"{{"header":{{"event":"result-generated"}},"payload":{{"output":{{"sentence":{{"sentence_id":1,"text":"{text}","sentence_end":{end}}}}}}}}}"#
                    )
                    .into(),
                )
            };
            let mut audio = 0;
            while let Some(Ok(m)) = ws.next().await {
                match m {
                    Message::Binary(b) => {
                        assert_eq!(b.len(), 3200);
                        audio += 1;
                    }
                    Message::Text(s) if s.contains("finish-task") => {
                        ws.send(sentence("good mor", false)).await.unwrap();
                        ws.send(sentence("Good morning.", true)).await.unwrap();
                        ws.send(Message::Text(r#"{"header":{"event":"task-finished"}}"#.into())).await.unwrap();
                    }
                    _ => {}
                }
            }
            audio
        });
        let host = TestHost::default();
        let inner =
            QwenLive::new("k".repeat(20), "qwen-audio-3.1-asr-flash-streaming".into(), &Default::default(), "intl");
        let mut p = Redirect(inner, url);
        let mut t = Transcript::new();
        let mut d = LiveDiagnostics::new("qwen", "m", "dictation", 16_000);
        let mut m = LatencyMetrics::default();
        let r = session_loop(&host, &mut p, &mut rx, &mut crx, &mut m, &mut t, &mut d, timeouts()).await;
        assert!(r.unwrap());
        assert_eq!(host.typed(), "Good morning.");
        assert!(host.has("partial good mor") && !host.has("warning"));
        assert_eq!(server.await.unwrap(), 4);
    }

    /// A protocol pointed at a local fake server, to test the real `connect` path without a provider.
    struct LocalProtocol(String);
    impl LiveProtocol for LocalProtocol {
        fn provider(&self) -> &'static str {
            "openai"
        }
        fn model(&self) -> &str {
            "test"
        }
        fn sample_rate(&self) -> u32 {
            16_000
        }
        fn frame_ms(&self) -> u32 {
            100
        }
        fn client_commits(&self) -> bool {
            false
        }
        fn request(&self) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, ProviderError> {
            super::super::protocol::build_request("openai", &self.0, &[("authorization", "Bearer test".into())])
        }
        fn setup_messages(&mut self) -> Vec<String> {
            vec![]
        }
        fn audio_message(&self, _: &[u8]) -> Message {
            Message::Text(String::new().into())
        }
        fn commit_message(&self) -> Option<String> {
            None
        }
        fn end_messages(&self, _: bool) -> Vec<String> {
            vec![]
        }
        fn parse(&mut self, _: &str) -> Vec<LiveEvent> {
            vec![]
        }
    }

    /// Answers one WebSocket upgrade request with the given HTTP status and body instead of `101`.
    fn refuse_upgrade(status: &'static str, body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/live", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let Ok((mut s, _)) = listener.accept() else { return };
            let mut buf = [0u8; 4096];
            let mut req = Vec::new();
            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => req.extend_from_slice(&buf[..n]),
                }
            }
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        });
        url
    }

    async fn connect(p: &mut dyn LiveProtocol) -> Result<session::Ws, ProviderError> {
        let mut d = LiveDiagnostics::new("openai", "test", "dictation", 16_000);
        session::open(p, timeouts(), &mut d, &|_| {}).await.map(|(ws, _)| ws)
    }

    #[tokio::test]
    async fn live_handshake_failures_are_classified() {
        let url = refuse_upgrade(
            "401 Unauthorized",
            r#"{"error":{"message":"Incorrect API key: sk-abcdefghijklmnopqrstuvwxyz0123"}}"#,
        );
        let e = connect(&mut LocalProtocol(url)).await.err().unwrap();
        assert_eq!(e.kind, ProviderErrorKind::Auth);
        assert!(!e.message.contains("sk-abc"), "keys never reach the UI: {}", e.message);

        let url = refuse_upgrade("429 Too Many Requests", r#"{"error":{"message":"You exceeded your current quota"}}"#);
        assert_eq!(connect(&mut LocalProtocol(url)).await.err().unwrap().kind, ProviderErrorKind::Quota);

        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = connect(&mut LocalProtocol(format!("ws://127.0.0.1:{port}/live"))).await.err().unwrap();
        assert_eq!(e.kind, ProviderErrorKind::Network);
    }

    #[test]
    fn errors_stay_on_the_widget_long_enough_to_read() {
        assert_eq!(widget_hide_delay("error", false), Duration::from_secs(8));
        assert_eq!(widget_hide_delay("idle", false), Duration::from_millis(1400));
        assert_eq!(widget_hide_delay("cancelled", false), Duration::from_millis(1400));
        assert_eq!(widget_hide_delay("idle", true), Duration::from_secs(4), "the no-words hint can be read");
    }

    #[test]
    fn clipboard_is_used_only_when_allowed_and_needed() {
        use Ending::*;
        // Never without the setting, never without text, never after a cancel.
        assert!(!clipboard_at_end(Failed, "onStop", true, true, false, true));
        assert!(!clipboard_at_end(Failed, "onStop", true, true, true, false));
        assert!(!clipboard_at_end(Cancelled, "onStop", true, true, true, true));
        // Typing failed: copy, whatever the ending.
        assert!(clipboard_at_end(Finished, "live", true, false, true, true));
        // A clean finish delivered everything: no copy.
        assert!(!clipboard_at_end(Finished, "onStop", false, false, true, true));
        assert!(!clipboard_at_end(Finished, "live", false, false, true, true));
        // An error in on-stop mode means nothing was typed.
        assert!(clipboard_at_end(Failed, "onStop", false, false, true, true));
        // An error in live mode: copy only if some finals were never typed.
        assert!(!clipboard_at_end(Failed, "live", false, false, true, true));
        assert!(clipboard_at_end(Failed, "live", false, true, true, true));
        // Preview mode never types, so an error there does not touch the clipboard.
        assert!(!clipboard_at_end(Failed, "preview", false, true, true, true));
    }

    #[test]
    fn after_an_error_waiting_finals_are_kept() {
        let mut t = Transcript::new();
        t.on_committed(id("a"));
        t.on_final(id("b"), "kept".into());
        assert!(ready(&mut t, false).is_empty(), "b waits for a");
        // The session fails before a's final: run_session takes the rest with finishing = true.
        assert_eq!(ready(&mut t, true), vec!["kept".to_string()]);
        assert_eq!(t.full_text, "kept", "the words are saved to the library, not lost");
    }

    fn id(s: &str) -> String {
        s.to_string()
    }

    fn ready(t: &mut Transcript, finishing: bool) -> Vec<String> {
        t.take_ready(finishing).into_iter().map(|(_, piece)| piece).collect()
    }

    #[test]
    fn ready_items_come_with_their_ids_in_commit_order() {
        let mut t = Transcript::new();
        t.on_committed(id("a"));
        t.on_final(id("b"), "two".into());
        t.on_final(id("a"), "one".into());
        let ids: Vec<String> = t.take_ready(false).into_iter().map(|(i, _)| i).collect();
        assert_eq!(ids, vec![id("a"), id("b")], "the app shows finals in the order they are typed");
    }

    #[test]
    fn finals_are_typed_once_and_in_commit_order() {
        let mut t = Transcript::new();
        t.on_committed(id("a"));
        t.on_committed(id("b"));
        // b finishes first: nothing may be typed until a is final.
        assert!(t.on_final(id("b"), "second".into()));
        assert!(ready(&mut t, false).is_empty());
        assert!(t.on_final(id("a"), "First".into()));
        assert_eq!(ready(&mut t, false), vec!["First".to_string(), " second".to_string()]);
        // A repeated final (e.g. resent after a reconnect) is ignored and never typed again.
        assert!(!t.on_final(id("a"), "First".into()));
        assert!(ready(&mut t, false).is_empty());
        assert_eq!(t.full_text, "First second");
        assert_eq!(t.finals_received, 2);
    }

    #[test]
    fn partials_are_revised_but_never_typed() {
        let mut t = Transcript::new();
        assert!(t.on_partial(id("a"), "hel".into()));
        assert!(t.on_partial(id("a"), "hello wor".into()));
        assert_eq!(t.partials.get("a").map(String::as_str), Some("hello wor"));
        assert!(ready(&mut t, true).is_empty(), "a partial is never inserted, even when finishing");
        assert_eq!(t.full_text, "");
        assert!(t.on_final(id("a"), "Hello world.".into()));
        assert!(t.partials.is_empty());
        // A late partial for an item that is already final must not come back (B-20).
        assert!(!t.on_partial(id("a"), "hello wor".into()));
        assert!(t.partials.is_empty());
        assert_eq!(ready(&mut t, false), vec!["Hello world.".to_string()]);
    }

    #[test]
    fn finishing_skips_items_that_never_got_a_final() {
        let mut t = Transcript::new();
        t.on_committed(id("a"));
        t.on_committed(id("b"));
        t.on_committed(id("c"));
        t.on_final(id("a"), "one".into());
        t.on_final(id("c"), "three".into());
        assert_eq!(ready(&mut t, false), vec!["one".to_string()], "b blocks c while the session runs");
        assert_eq!(ready(&mut t, true), vec![" three".to_string()], "at the end the unfinished b is skipped");
        assert_eq!(t.full_text, "one three");
    }

    #[tokio::test]
    async fn formatted_phrases_go_out_in_speaking_order() {
        let mut t = Transcript::new();
        let work = |task| Work { task, heard: Arc::default() };
        let slow = tokio::spawn(async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            Some(crate::transcription::smart::Written { text: "He said, \"Go.\"".into(), goes_on: false })
        });
        let out = |id: &str, text: &str, formatting| Outgoing {
            item_id: id.into(),
            text: text.into(),
            goes_on: false,
            formatting,
        };
        t.outgoing.push_back(out("a", "he said go", Some(work(slow))));
        t.outgoing.push_back(out("b", "then we left", Some(work(tokio::spawn(async { None })))));
        t.outgoing.push_back(out("c", "last", Some(work(tokio::spawn(std::future::pending())))));
        assert!(t.next_out(false).is_none(), "the first phrase is not ready");
        t.formatted().await;
        assert_eq!(t.next_out(false).unwrap().piece, "He said, \"Go.\"");
        t.formatted().await;
        // Formatting failed: the recognised words are used.
        assert_eq!(t.next_out(false).unwrap().piece, " then we left");
        assert!(t.next_out(false).is_none());
        // Cancelled or failed session: nothing is lost.
        assert_eq!(t.next_out(true).unwrap().text, "last");
        assert_eq!(t.out_text, "He said, \"Go.\" then we left last");
        assert!(t.next_out(true).is_none());
        // What was already heard a second time is used, also when nobody waits for the correction.
        let heard = Arc::new(Mutex::new(Some("Yo hablo español.".to_string())));
        let half = Work { task: tokio::spawn(std::future::pending()), heard };
        t.outgoing.push_back(out("d", "Here's my helpless manual.", Some(half)));
        assert_eq!(t.next_out(true).unwrap().text, "Yo hablo español.");
    }

    #[test]
    fn a_sentence_goes_on_after_an_early_full_stop() {
        let mut t = Transcript::new();
        let say = |t: &mut Transcript, text: &str, goes_on: bool| {
            t.outgoing.push_back(Outgoing { item_id: id("x"), text: text.into(), goes_on, formatting: None });
            let r = t.next_out(false).unwrap();
            t.queue_typing(&r);
            r
        };
        say(&mut t, "I went to the market.", false);
        // Not typed yet: the full stop is simply left out.
        say(&mut t, "and bought two shirts.", true);
        assert_eq!(t.untyped, "I went to the market and bought two shirts.");
        assert!(!t.untyped_goes_on);
        // Typed: the next words have to take the full stop back first.
        t.untyped.clear();
        let r = say(&mut t, ", which were cheap.", true);
        assert_eq!((r.piece.as_str(), r.goes_on), (", which were cheap.", true));
        assert!(t.untyped_goes_on);
        assert_eq!(t.out_text, "I went to the market and bought two shirts, which were cheap.");
        // There is no full stop to take back after a question.
        t.untyped.clear();
        t.untyped_goes_on = false;
        say(&mut t, "Really?", false);
        assert!(!say(&mut t, "yes.", true).goes_on);
        assert!(!t.untyped_goes_on);
    }

    #[test]
    fn a_continued_phrase_is_recognised_without_a_model() {
        assert!(continues("I went home.", "and slept"));
        assert!(!continues("I went home.", "And slept"));
        assert!(!continues("I went home", "and slept"), "there is no full stop in the way");
        assert!(!continues("मैं घर गया।", "और सो गया"), "no capital letters: cannot be known");
        assert!(!continues("", "and"));
    }

    #[test]
    fn blank_finals_and_spacing() {
        let mut t = Transcript::new();
        t.on_final(id("a"), "  Line one\n".into());
        t.on_final(id("b"), "   ".into());
        t.on_final(id("c"), "two".into());
        assert_eq!(ready(&mut t, false), vec!["Line one".to_string(), " two".to_string()]);
        assert_eq!(t.full_text, "Line one two");
    }
}

#[cfg(test)]
#[path = "live_check.rs"]
mod live_check;
