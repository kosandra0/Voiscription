//! System-wide dictation: microphone -> live provider WebSocket -> partial/final text ->
//! insertion into the window that was focused when dictation started.
//!
//! Guarantees:
//! * Capture starts immediately; audio is queued (bounded) while the socket connects.
//! * Partial text is shown in the app/widget only; it is never inserted.
//! * Each final utterance is inserted at most once, in commit order (live insertion mode).
//! * Cancel never inserts anything. A failed connection ends the session visibly.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::gemini::GeminiLive;
use super::openai::OpenAiLive;
use super::protocol::{close_error, LiveEvent, LiveProtocol};
use super::types::{ProviderError, ProviderErrorKind, TranscriptionOptions};
use crate::audio::capture::{self, AudioMsg, CaptureConfig, CaptureHandle, StreamTarget};
use crate::error::{AppError, AppResult};
use crate::events::{self, emit, notice};
use crate::insertion::{self, InsertOutcome, WindowTarget};
use crate::security::{self, SecretProvider};
use crate::state::AppState;
use crate::storage::transcripts::{self, NewSegment, NewTranscript};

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
    last_metrics: Mutex<Vec<LatencyMetrics>>,
    /// Latest state and the visible tail of the text, so a window opened mid-session (e.g. the
    /// lazily created widget) can show the current state instead of waiting for the next event.
    snapshot: Mutex<DictationSnapshot>,
}

/// Maximum characters of finalized text kept for the snapshot (display only).
const SNAPSHOT_TAIL_CHARS: usize = 400;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct DictationSnapshot {
    pub state: Option<DictationStatePayload>,
    pub final_text: String,
    pub partial: String,
    /// Unix time in ms when the current/last session started (for elapsed-time displays).
    pub started_at_ms: Option<u64>,
}

impl DictationSnapshot {
    /// Applies a state change. A new session ("connecting") clears the text of the previous one.
    pub fn apply_state(&mut self, p: &DictationStatePayload) {
        if p.state == "connecting" {
            self.final_text.clear();
            self.partial.clear();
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
    pub fn apply_final(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if !self.final_text.is_empty() {
            self.final_text.push(' ');
        }
        self.final_text.push_str(text);
        let n = self.final_text.chars().count();
        if n > SNAPSHOT_TAIL_CHARS {
            self.final_text = self.final_text.chars().skip(n - SNAPSHOT_TAIL_CHARS).collect();
        }
        self.partial.clear();
    }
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

    pub fn is_active(&self) -> bool {
        self.active.lock().map(|a| a.is_some()).unwrap_or(false)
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

struct SessionCtx {
    session_id: String,
    provider: String,
    model: String,
    mode: String,
    target: Option<WindowTarget>,
    target_policy: String,
    clipboard_fallback: bool,
    save_history: bool,
    started: Instant,
    device: String,
}

/// Records the state in the snapshot, then emits it to all windows.
fn emit_state(app: &AppHandle, p: DictationStatePayload) {
    app.state::<AppState>().dictation.update_snapshot(|s| s.apply_state(&p));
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
    let settings = state.settings();
    let provider = settings.ai.live_provider.clone();
    if provider.is_empty() {
        return Err(AppError::Validation(
            "Choose a live transcription provider under AI Providers (OpenAI or Gemini) first.".into(),
        ));
    }
    let secret = SecretProvider::parse(&provider)?;
    let key = security::require_key(secret)?;
    let opts = TranscriptionOptions {
        language: Some(settings.voice.language.clone()).filter(|l| !l.is_empty()),
        vocabulary: settings.voice.vocabulary.clone(),
    };
    let protocol: Box<dyn LiveProtocol> = match provider.as_str() {
        "openai" => Box::new(OpenAiLive::new(
            key,
            settings.ai.models.openai_live.clone(),
            &opts,
            settings.ai.openai_live_delay.clone(),
        )),
        "gemini" => Box::new(GeminiLive::new(key, settings.ai.models.gemini_live.clone(), &opts)),
        _ => return Err(AppError::Validation("Unsupported live provider".into())),
    };
    if protocol.model().is_empty() {
        return Err(AppError::Validation("Set a live transcription model under AI Providers.".into()));
    }
    let session_id = uuid::Uuid::new_v4().to_string();
    let (audio_tx, audio_rx) = mpsc::channel::<AudioMsg>(100);
    let (control_tx, control_rx) = mpsc::channel::<Control>(4);

    let level_app = app.clone();
    let err_app = app.clone();
    let interval = if state.is_low_resource() { 120 } else { 60 };
    let capture = capture::start(CaptureConfig {
        device_id: settings.audio.input_device_id.clone(),
        auto_fallback: settings.audio.auto_fallback,
        wav_path: None,
        stream: Some(StreamTarget {
            rate: protocol.sample_rate(),
            frame_ms: protocol.frame_ms(),
            tx: audio_tx,
            vad: protocol.client_commits(),
        }),
        level_interval_ms: interval,
        on_level: Some(Box::new(move |rms, peak| {
            emit(&level_app, events::AUDIO_LEVEL, events::LevelPayload { source: "dictation", rms, peak });
        })),
        on_error: Some(std::sync::Arc::new(move |msg: String| {
            tracing::warn!("microphone error during dictation: {msg}");
            notice(&err_app, "error", "The microphone stopped working. Voice typing was stopped; text so far is kept.");
            let app2 = err_app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = stop(&app2).await;
            });
        })),
    })?;
    if capture.info.fell_back_to_default {
        notice(
            app,
            "warning",
            format!("Selected microphone unavailable; using the default device ({}).", capture.info.device_name),
        );
    }
    let capture_ms = t0.elapsed().as_millis() as u64;
    let ctx = SessionCtx {
        session_id: session_id.clone(),
        provider: provider.clone(),
        model: protocol.model().to_string(),
        mode: settings.voice.insertion_mode.clone(),
        target,
        target_policy: settings.voice.target_policy.clone(),
        clipboard_fallback: settings.voice.clipboard_fallback,
        save_history: settings.voice.save_history,
        started: t0,
        device: capture.info.device_name.clone(),
    };
    tracing::info!("dictation started via {origin} (provider {provider}, mode {})", ctx.mode);
    emit_state(
        app,
        DictationStatePayload {
            session_id: session_id.clone(),
            state: "connecting",
            provider: provider.clone(),
            mode: ctx.mode.clone(),
            text: None,
            error: None,
            device: Some(ctx.device.clone()),
        },
    );
    *state.dictation.active.lock().map_err(|_| AppError::Internal("state lock".into()))? =
        Some(Active { capture: Some(capture), control: control_tx });
    if settings.voice.widget_enabled {
        crate::widget::show(app);
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        run_session(app2, protocol, audio_rx, control_rx, ctx, capture_ms).await;
    });
    Ok(session_id)
}

/// Stops listening and finalizes (waits for the provider's final text).
pub async fn stop(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    let capture = {
        let mut guard = state.dictation.active.lock().map_err(|_| AppError::Internal("state lock".into()))?;
        match guard.as_mut() {
            Some(a) => a.capture.take(),
            None => return Ok(()),
        }
    };
    if let Some(c) = capture {
        // Joining audio threads blocks briefly: keep it off the async workers.
        let _ = tauri::async_runtime::spawn_blocking(move || c.stop()).await;
    }
    Ok(())
}

/// Cancels without inserting anything.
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

struct Transcript {
    order: Vec<String>,
    finals: HashMap<String, String>,
    partials: HashMap<String, String>,
    inserted_upto: usize,
    full_text: String,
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
            partials: HashMap::new(),
            inserted_upto: 0,
            full_text: String::new(),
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
        self.partials.insert(item_id, text);
        true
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
        self.finals.insert(item_id, text);
        true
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
    mut protocol: Box<dyn LiveProtocol>,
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
    let outcome =
        session_loop(&app, protocol.as_mut(), &mut audio_rx, &mut control_rx, &ctx, &mut metrics, &mut t).await;

    // Drain any audio still queued so the capture worker can never block on a full channel.
    audio_rx.close();
    let state = app.state::<AppState>();
    let leftover_capture = state.dictation.active.lock().ok().and_then(|mut g| g.take()).and_then(|a| a.capture);
    if let Some(c) = leftover_capture {
        let o = tauri::async_runtime::spawn_blocking(move || c.stop()).await;
        if let Ok(o) = o {
            metrics.dropped_audio_chunks = o.dropped_chunks;
        }
    }
    metrics.completed_ms = Some(ctx.started.elapsed().as_millis() as u64);
    metrics.utterances = t.finals_received;

    let (final_state, error) = match &outcome {
        Ok(true) => ("idle", None),
        Ok(false) => ("cancelled", None),
        Err(e) => ("error", Some(e.to_string())),
    };

    if outcome.is_ok() || !t.full_text.is_empty() {
        // Flush everything finalized (in order) for live mode; insert all for on-stop mode.
        if matches!(outcome, Ok(true)) {
            flush_inserts(&app, &ctx, &mut t, true).await;
            if ctx.mode == "onStop" && !t.full_text.trim().is_empty() {
                let text = t.full_text.trim().to_string();
                insert_with_policy(&app, &ctx, &mut t, text).await;
            }
        }
    }
    // After an error, finals that arrived but were waiting for an earlier utterance are kept: shown and saved,
    // but not typed (B-22).
    let mut untyped_finals = false;
    if outcome.is_err() {
        for (item_id, piece) in t.take_ready(true) {
            untyped_finals = true;
            show_final(&app, &ctx, &item_id, piece.trim());
        }
    }
    // Errors are reported once, through the final dictation state below.
    let text = t.full_text.trim().to_string();
    let ending = match outcome {
        Ok(true) => Ending::Finished,
        Ok(false) => Ending::Cancelled,
        Err(_) => Ending::Failed,
    };
    if clipboard_at_end(ending, &ctx.mode, t.insertion_failed, untyped_finals, ctx.clipboard_fallback, !text.is_empty())
    {
        copy_to_clipboard(&app, &text);
    }
    if !matches!(outcome, Ok(false)) && ctx.save_history && !text.is_empty() {
        let title = format!("Dictation {}", chrono::Local::now().format("%Y-%m-%d %H:%M"));
        let segments: Vec<NewSegment> = t
            .order
            .iter()
            .filter_map(|id| t.finals.get(id))
            .filter(|s| !s.trim().is_empty())
            .map(|s| NewSegment { text: s.trim().to_string(), start_ms: None, end_ms: None, speaker: None })
            .collect();
        let res = transcripts::insert_completed(
            &state.db,
            &NewTranscript {
                title,
                source_type: "dictation".into(),
                source_id: None,
                source_path: None,
                text: text.clone(),
                detected_language: None,
                provider: ctx.provider.clone(),
                model: ctx.model.clone(),
                duration_ms: Some(ctx.started.elapsed().as_millis() as i64),
                segments,
            },
        );
        match res {
            Ok(_) => emit(&app, events::LIBRARY_CHANGED, ()),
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
    let delay = widget_hide_delay(final_state);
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
fn widget_hide_delay(final_state: &str) -> Duration {
    if final_state == "error" {
        Duration::from_secs(8)
    } else {
        Duration::from_millis(1400)
    }
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(protocol: &dyn LiveProtocol) -> Result<Ws, ProviderError> {
    let p = protocol.provider();
    let req = protocol.request()?;
    let fut = tokio_tungstenite::connect_async(req);
    match tokio::time::timeout(Duration::from_secs(15), fut).await {
        Err(_) => Err(ProviderError::new(p, ProviderErrorKind::Timeout, "Connecting to the live service timed out.")),
        Ok(Err(e)) => Err(map_ws_error(p, e)),
        Ok(Ok((ws, _resp))) => Ok(ws),
    }
}

fn map_ws_error(p: &str, e: tokio_tungstenite::tungstenite::Error) -> ProviderError {
    use tokio_tungstenite::tungstenite::Error as E;
    match e {
        E::Http(resp) => {
            let status = resp.status().as_u16();
            let body = resp.body().as_ref().map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_default();
            ProviderError::from_status(p, status, &body)
        }
        E::Io(_) => ProviderError::new(
            p,
            ProviderErrorKind::Network,
            "Could not reach the live service. Check your connection.",
        ),
        E::Tls(_) => ProviderError::new(p, ProviderErrorKind::Network, "Secure connection to the live service failed."),
        E::ConnectionClosed | E::AlreadyClosed => {
            ProviderError::new(p, ProviderErrorKind::Closed, "The live connection closed.")
        }
        _ => ProviderError::new(p, ProviderErrorKind::Network, "Live connection error."),
    }
}

/// Returns Ok(true) when finished normally, Ok(false) when cancelled.
async fn session_loop(
    app: &AppHandle,
    protocol: &mut dyn LiveProtocol,
    audio_rx: &mut mpsc::Receiver<AudioMsg>,
    control_rx: &mut mpsc::Receiver<Control>,
    ctx: &SessionCtx,
    metrics: &mut LatencyMetrics,
    t: &mut Transcript,
) -> AppResult<bool> {
    let p = protocol.provider();
    let mut audio_since_commit = false;
    let mut ending = false;
    let mut end_deadline: Option<tokio::time::Instant> = None;
    let mut reconnects = 0u32;

    'connection: loop {
        let mut ws = tokio::select! {
            r = connect(protocol) => r?,
            Some(Control::Cancel) = control_rx.recv() => return Ok(false),
        };
        for m in protocol.setup_messages() {
            ws.send(Message::Text(m.into())).await.map_err(|e| AppError::Provider(map_ws_error(p, e)))?;
        }
        // Wait for the session to be ready before sending audio (audio stays queued meanwhile).
        let ready_deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        loop {
            tokio::select! {
                msg = ws.next() => match msg {
                    Some(Ok(Message::Text(txt))) => {
                        let evs = protocol.parse(txt.as_str());
                        let mut ready = false;
                        for ev in evs {
                            match ev {
                                LiveEvent::Ready => ready = true,
                                LiveEvent::Error(e) => return Err(AppError::Provider(e)),
                                other => handle_event(app, ctx, metrics, t, other).await,
                            }
                        }
                        if ready { break; }
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let (code, reason) = frame.map(|f| (u16::from(f.code), f.reason.as_str().to_string())).unwrap_or((1006, String::new()));
                        return Err(AppError::Provider(close_error(p, code, &reason)));
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(AppError::Provider(map_ws_error(p, e))),
                    None => return Err(AppError::Provider(ProviderError::new(p, ProviderErrorKind::Closed, "The live connection closed during setup."))),
                },
                _ = tokio::time::sleep_until(ready_deadline) => {
                    return Err(AppError::Provider(ProviderError::new(p, ProviderErrorKind::Timeout, "The live service did not confirm the session.")));
                }
                Some(Control::Cancel) = control_rx.recv() => { let _ = ws.close(None).await; return Ok(false); }
            }
        }
        if metrics.socket_ready_ms.is_none() {
            metrics.socket_ready_ms = Some(ctx.started.elapsed().as_millis() as u64);
            emit_state(
                app,
                DictationStatePayload {
                    session_id: ctx.session_id.clone(),
                    state: "listening",
                    provider: ctx.provider.clone(),
                    mode: ctx.mode.clone(),
                    text: None,
                    error: None,
                    device: Some(ctx.device.clone()),
                },
            );
            crate::hotkeys::set_cancel_shortcut(app, true);
        }
        let mut go_away = false;

        loop {
            if ending && is_settled(protocol, t) {
                let _ = ws.close(None).await;
                return Ok(true);
            }
            let deadline = end_deadline.unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600));
            tokio::select! {
                biased;
                Some(Control::Cancel) = control_rx.recv() => {
                    let _ = ws.close(None).await;
                    return Ok(false);
                }
                msg = audio_rx.recv(), if !ending => {
                    match msg {
                        Some(AudioMsg::Pcm(bytes)) => {
                            ws.send(Message::Text(protocol.audio_message(&bytes).into())).await
                                .map_err(|e| AppError::Provider(map_ws_error(p, e)))?;
                            audio_since_commit = true;
                            if metrics.first_audio_sent_ms.is_none() {
                                metrics.first_audio_sent_ms = Some(ctx.started.elapsed().as_millis() as u64);
                            }
                        }
                        Some(AudioMsg::Commit) => {
                            if protocol.client_commits() && audio_since_commit {
                                if let Some(c) = protocol.commit_message() {
                                    ws.send(Message::Text(c.into())).await.map_err(|e| AppError::Provider(map_ws_error(p, e)))?;
                                    t.commits_sent += 1;
                                }
                                audio_since_commit = false;
                            }
                        }
                        Some(AudioMsg::End { pending_speech }) => {
                            let msgs = protocol.end_messages(pending_speech && audio_since_commit);
                            if protocol.client_commits() && pending_speech && audio_since_commit {
                                t.commits_sent += 1;
                            }
                            for m in msgs {
                                ws.send(Message::Text(m.into())).await.map_err(|e| AppError::Provider(map_ws_error(p, e)))?;
                            }
                            ending = true;
                            let grace = if protocol.client_commits() { 10 } else { 5 };
                            end_deadline = Some(tokio::time::Instant::now() + Duration::from_secs(grace));
                            emit_state(app, DictationStatePayload {
                                session_id: ctx.session_id.clone(), state: "finishing", provider: ctx.provider.clone(),
                                mode: ctx.mode.clone(), text: None, error: None, device: Some(ctx.device.clone()),
                            });
                        }
                        None => {
                            ending = true;
                            end_deadline = Some(tokio::time::Instant::now() + Duration::from_secs(5));
                        }
                    }
                }
                msg = ws.next() => match msg {
                    Some(Ok(Message::Text(txt))) => {
                        for ev in protocol.parse(txt.as_str()) {
                            match ev {
                                LiveEvent::Error(e) => {
                                    let _ = ws.close(None).await;
                                    return Err(AppError::Provider(e));
                                }
                                LiveEvent::GoAway => go_away = true,
                                LiveEvent::Ready => {}
                                other => handle_event(app, ctx, metrics, t, other).await,
                            }
                        }
                    }
                    Some(Ok(Message::Close(frame))) => {
                        if ending {
                            return Ok(true);
                        }
                        if go_away && protocol.can_resume() && reconnects < 20 {
                            reconnects += 1;
                            tracing::info!("live session resuming after goAway");
                            continue 'connection;
                        }
                        let (code, reason) = frame.map(|f| (u16::from(f.code), f.reason.as_str().to_string())).unwrap_or((1006, String::new()));
                        return Err(AppError::Provider(close_error(p, code, &reason)));
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        if ending { return Ok(true); }
                        if go_away && protocol.can_resume() && reconnects < 20 {
                            reconnects += 1;
                            continue 'connection;
                        }
                        return Err(AppError::Provider(map_ws_error(p, e)));
                    }
                    None => {
                        if ending { return Ok(true); }
                        if go_away && protocol.can_resume() && reconnects < 20 {
                            reconnects += 1;
                            continue 'connection;
                        }
                        return Err(AppError::Provider(ProviderError::new(p, ProviderErrorKind::Closed, "The live connection closed unexpectedly.")));
                    }
                },
                _ = tokio::time::sleep_until(deadline), if end_deadline.is_some() => {
                    if !is_settled(protocol, t) {
                        notice(app, "warning", "The provider did not finalize the last words in time; the latest partial text was discarded.");
                    }
                    let _ = ws.close(None).await;
                    return Ok(true);
                }
            }
        }
    }
}

fn is_settled(protocol: &dyn LiveProtocol, t: &Transcript) -> bool {
    if protocol.client_commits() {
        t.finals_received >= t.commits_sent
    } else {
        t.partials.values().all(|p| p.trim().is_empty())
    }
}

async fn handle_event(
    app: &AppHandle,
    ctx: &SessionCtx,
    metrics: &mut LatencyMetrics,
    t: &mut Transcript,
    ev: LiveEvent,
) {
    match ev {
        LiveEvent::Partial { item_id, text } => {
            if !t.on_partial(item_id.clone(), text.clone()) {
                return;
            }
            if metrics.first_partial_ms.is_none() {
                metrics.first_partial_ms = Some(ctx.started.elapsed().as_millis() as u64);
            }
            emit(
                app,
                events::TRANSCRIPTION_PARTIAL,
                TextPayload { session_id: &ctx.session_id, item_id: &item_id, text: &text },
            );
            app.state::<AppState>().dictation.update_snapshot(|s| s.apply_partial(&text));
        }
        LiveEvent::Committed { item_id } => t.on_committed(item_id),
        LiveEvent::Final { item_id, text } => {
            if !t.on_final(item_id.clone(), text.clone()) {
                return;
            }
            if metrics.first_final_ms.is_none() {
                metrics.first_final_ms = Some(ctx.started.elapsed().as_millis() as u64);
            }
            flush_inserts(app, ctx, t, false).await;
        }
        LiveEvent::Warning(w) => notice(app, "warning", w),
        LiveEvent::Ready | LiveEvent::GoAway | LiveEvent::Error(_) => {}
    }
}

/// Appends finalized utterances (in commit order) to the session text and, in live mode,
/// inserts them. Stops at the first item whose final text has not arrived yet.
/// Finals are shown (app, widget snapshot) in the same order as they are typed, not in arrival order: a provider
/// may finish a later utterance first.
async fn flush_inserts(app: &AppHandle, ctx: &SessionCtx, t: &mut Transcript, finishing: bool) {
    for (item_id, piece) in t.take_ready(finishing) {
        show_final(app, ctx, &item_id, piece.trim());
        if ctx.mode == "live" {
            insert_with_policy(app, ctx, t, piece).await;
        }
    }
}

async fn insert_with_policy(app: &AppHandle, ctx: &SessionCtx, t: &mut Transcript, text: String) {
    let original = ctx.target;
    let policy = ctx.target_policy.clone();
    let res = tauri::async_runtime::spawn_blocking(move || -> AppResult<(InsertOutcome, &'static str)> {
        let Some(orig) = original.filter(|w| insertion::is_valid(*w) && !insertion::belongs_to_current_process(*w))
        else {
            return Ok((InsertOutcome::NoTarget, "preview"));
        };
        let current = insertion::foreground();
        let target = match current {
            Some(c) if c == orig => orig,
            Some(c) if insertion::belongs_to_current_process(c) => {
                // The user clicked our widget/window: give focus back to the original target.
                insertion::focus(orig);
                std::thread::sleep(Duration::from_millis(120));
                orig
            }
            Some(c) if policy == "current" => c,
            _ => return Ok((InsertOutcome::NoTarget, "focus-changed")),
        };
        Ok((insertion::insert_text(Some(target), &text)?, "ok"))
    })
    .await;
    match res {
        Ok(Ok((InsertOutcome::Inserted, _))) => t.inserted_any = true,
        Ok(Ok((InsertOutcome::SkippedPassword, _))) => {
            notice(app, "warning", "Text was not typed because a password field has focus. It is kept in Voiscrption.")
        }
        Ok(Ok((InsertOutcome::FocusChanged, _))) | Ok(Ok((InsertOutcome::NoTarget, "focus-changed"))) => {
            if !t.preview_notice_sent {
                t.preview_notice_sent = true;
                notice(
                    app,
                    "info",
                    "The focused window changed, so text was kept in Voiscrption (see Voice Typing > target window).",
                );
            }
        }
        Ok(Ok((InsertOutcome::NoTarget, reason))) => {
            if !t.preview_notice_sent {
                t.preview_notice_sent = true;
                let msg = if reason == "focus-changed" {
                    "The focused window changed, so text was kept in Voiscrption (see Settings > Voice typing)."
                } else {
                    "No other app was focused when dictation started, so the text is shown here only."
                };
                notice(app, "info", msg);
            }
        }
        Ok(Err(e)) => {
            tracing::warn!("text insertion failed: {}", e.kind());
            if !t.insertion_failed {
                t.insertion_failed = true;
                let tail = if ctx.clipboard_fallback {
                    "The session text will be copied to the clipboard when you stop."
                } else {
                    "The text is kept in Voiscrption."
                };
                notice(app, "warning", format!("{e} {tail}"));
            }
        }
        Err(_) => t.insertion_failed = true,
    }
}

fn show_final(app: &AppHandle, ctx: &SessionCtx, item_id: &str, text: &str) {
    emit(app, events::TRANSCRIPTION_FINAL, TextPayload { session_id: &ctx.session_id, item_id, text });
    app.state::<AppState>().dictation.update_snapshot(|s| s.apply_final(text));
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
        Err(_) => notice(app, "error", "Typing and clipboard copy both failed; the text is kept in Voiscrption."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(state: &'static str) -> DictationStatePayload {
        DictationStatePayload {
            session_id: "s".into(),
            state,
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
        assert!(s.started_at_ms.is_some());
        s.apply_state(&payload("listening"));
        s.apply_partial("hel");
        s.apply_final("Hello.");
        s.apply_partial("wor");
        s.apply_final("World.");
        assert_eq!(s.final_text, "Hello. World.");
        assert_eq!(s.partial, "");
        s.apply_partial("pending");
        s.apply_state(&payload("idle"));
        assert_eq!(s.partial, "", "a finished session shows no unconfirmed words");
        assert_eq!(s.state.as_ref().unwrap().state, "idle");
        s.apply_state(&payload("connecting"));
        assert_eq!(s.final_text, "", "a new session starts empty");
    }

    #[test]
    fn snapshot_keeps_only_a_bounded_tail() {
        let mut s = DictationSnapshot::default();
        for _ in 0..100 {
            s.apply_final("ééééé wörds");
        }
        assert_eq!(s.final_text.chars().count(), SNAPSHOT_TAIL_CHARS);
        assert!(s.final_text.ends_with("wörds"));
        s.apply_final("   ");
        assert!(s.final_text.ends_with("wörds"), "blank finals are ignored");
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
        fn setup_messages(&self) -> Vec<String> {
            vec![]
        }
        fn audio_message(&self, _: &[u8]) -> String {
            String::new()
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

    #[tokio::test]
    async fn live_handshake_failures_are_classified() {
        let url = refuse_upgrade(
            "401 Unauthorized",
            r#"{"error":{"message":"Incorrect API key: sk-abcdefghijklmnopqrstuvwxyz0123"}}"#,
        );
        let e = connect(&LocalProtocol(url)).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Auth);
        assert!(!e.message.contains("sk-abc"), "keys never reach the UI: {}", e.message);

        let url = refuse_upgrade("429 Too Many Requests", r#"{"error":{"message":"You exceeded your current quota"}}"#);
        assert_eq!(connect(&LocalProtocol(url)).await.unwrap_err().kind, ProviderErrorKind::Quota);

        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = connect(&LocalProtocol(format!("ws://127.0.0.1:{port}/live"))).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Network);
    }

    #[test]
    fn errors_stay_on_the_widget_long_enough_to_read() {
        assert_eq!(widget_hide_delay("error"), Duration::from_secs(8));
        assert_eq!(widget_hide_delay("idle"), Duration::from_millis(1400));
        assert_eq!(widget_hide_delay("cancelled"), Duration::from_millis(1400));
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
