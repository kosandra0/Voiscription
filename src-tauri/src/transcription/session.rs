//! Opening a live session: typed stages, bounded timeouts and secret-free diagnostics.
//! Independent of the app handle, so the whole handshake is tested against a local mock server.

use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio_tungstenite::tungstenite::Message;

use super::protocol::{close_error, LiveEvent, LiveProtocol};
use super::types::{display_name, scrub, ProviderError, ProviderErrorKind};

pub type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// How far a live session got. Emitted to the UI and recorded (with times) for diagnostics.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LiveStage {
    Idle,
    Connecting,
    Authenticating,
    SendingSetup,
    AwaitingSetupComplete,
    /// Local speech engine only: the model is being read from disk.
    LoadingModel,
    Ready,
    Streaming,
    Reconnecting,
    Closing,
    Completed,
    Failed,
}

impl LiveStage {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Connecting => "connecting to the server",
            Self::Authenticating => "opening the secure, authenticated connection",
            Self::SendingSetup => "sending the session setup",
            Self::AwaitingSetupComplete => "waiting for the setup confirmation",
            Self::LoadingModel => "loading the speech model",
            Self::Ready => "ready",
            Self::Streaming => "streaming audio",
            Self::Reconnecting => "reconnecting",
            Self::Closing => "closing",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StageMark {
    pub stage: LiveStage,
    pub at_ms: u64,
}

const MAX_STAGES: usize = 60;
const MAX_KINDS: usize = 16;

/// Facts about the last live session that are safe to copy: no key, URL query, audio or transcript text.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LiveDiagnostics {
    pub provider: String,
    pub model: String,
    /// "dictation" or "session test (no audio)".
    pub purpose: &'static str,
    pub credential: &'static str,
    pub host: String,
    /// Path of the endpoint (contains the API version), without any query string.
    pub endpoint: String,
    pub started_at: String,
    pub stages: Vec<StageMark>,
    pub setup_confirmed: bool,
    pub text_frames: u32,
    pub binary_frames: u32,
    pub malformed_frames: u32,
    /// Names of the message types received (never their content).
    pub message_kinds: Vec<String>,
    pub sample_rate: u32,
    pub close_code: Option<u16>,
    pub error_kind: Option<&'static str>,
    pub error: Option<String>,
    pub reconnects: u32,
    #[serde(skip)]
    t0: Instant,
}

impl LiveDiagnostics {
    pub fn new(provider: &str, model: &str, purpose: &'static str, sample_rate: u32) -> Self {
        LiveDiagnostics {
            provider: provider.into(),
            model: model.into(),
            purpose,
            credential: if provider == "local" { "none (on this PC)" } else { "API key" },
            host: String::new(),
            endpoint: String::new(),
            started_at: crate::storage::db::now_iso(),
            stages: vec![StageMark { stage: LiveStage::Idle, at_ms: 0 }],
            setup_confirmed: false,
            text_frames: 0,
            binary_frames: 0,
            malformed_frames: 0,
            message_kinds: Vec::new(),
            sample_rate,
            close_code: None,
            error_kind: None,
            error: None,
            reconnects: 0,
            t0: Instant::now(),
        }
    }

    pub fn stage(&self) -> LiveStage {
        self.stages.last().map(|s| s.stage).unwrap_or(LiveStage::Idle)
    }

    pub fn enter(&mut self, stage: LiveStage) {
        if self.stage() != stage && self.stages.len() < MAX_STAGES {
            self.stages.push(StageMark { stage, at_ms: self.t0.elapsed().as_millis() as u64 });
        }
    }

    pub fn fail(&mut self, kind: &'static str, message: &str) {
        self.enter(LiveStage::Failed);
        self.error_kind = Some(kind);
        self.error = Some(scrub(&message.chars().take(400).collect::<String>()));
    }

    fn note_kind(&mut self, json: &str) {
        for k in message_kinds(json) {
            if self.message_kinds.len() < MAX_KINDS && !self.message_kinds.contains(&k) {
                self.message_kinds.push(k);
            }
        }
    }

    /// Plain-text report for "Copy diagnostics".
    pub fn report(&self, app_version: &str, windows: &str) -> String {
        let mut out = format!(
            "Voiscription live session diagnostics (no keys, audio or transcript text)\n\
             App: {app_version}\nWindows: {windows}\nStarted: {}\nPurpose: {}\nProvider: {}\nModel: {}\n\
             Credential type: {}\nEndpoint: {}{}\nAudio: PCM 16-bit little-endian, mono, {} Hz\n\
             Setup confirmed by server: {}\nFrames received: {} text, {} binary, {} unreadable\n\
             Message types received: {}\nReconnects: {}\nClose code: {}\nError: {}\nStages:\n",
            self.started_at,
            self.purpose,
            display_name(&self.provider),
            self.model,
            self.credential,
            if self.host.is_empty() { "(none)" } else { &self.host },
            self.endpoint,
            self.sample_rate,
            if self.setup_confirmed { "yes" } else { "no" },
            self.text_frames,
            self.binary_frames,
            self.malformed_frames,
            if self.message_kinds.is_empty() { "none".into() } else { self.message_kinds.join(", ") },
            self.reconnects,
            self.close_code.map(|c| c.to_string()).unwrap_or_else(|| "none".into()),
            match (&self.error_kind, &self.error) {
                (Some(k), Some(e)) => format!("[{k}] {e}"),
                _ => "none".into(),
            },
        );
        for s in &self.stages {
            out.push_str(&format!("  {:>7} ms  {}\n", s.at_ms, s.stage.describe()));
        }
        out
    }
}

/// Type names in a server message: its `type`, its `header.event`, or its top-level field names.
fn message_kinds(json: &str) -> Vec<String> {
    let clean = |s: &str| -> Option<String> {
        let k: String =
            s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).take(60).collect();
        (!k.is_empty()).then_some(k)
    };
    let Ok(serde_json::Value::Object(o)) = serde_json::from_str::<serde_json::Value>(json) else {
        return vec![];
    };
    if let Some(t) = o.get("type").and_then(|t| t.as_str()) {
        return clean(t).into_iter().collect();
    }
    if let Some(e) = o.get("header").and_then(|h| h.get("event")).and_then(|e| e.as_str()) {
        return clean(e).into_iter().collect();
    }
    o.keys().take(6).filter_map(|k| clean(k)).collect()
}

/// What one WebSocket message means to the session.
pub enum Incoming {
    Events(Vec<LiveEvent>),
    Closed(ProviderError),
    Nothing,
}

/// Decodes one server message. Providers send their JSON in text **or binary** frames (Google's Live API uses
/// binary ones), so both are parsed the same way.
pub fn decode(
    protocol: &mut dyn LiveProtocol,
    diag: &mut LiveDiagnostics,
    msg: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> Incoming {
    let p = protocol.provider();
    let text = match msg {
        Some(Ok(Message::Text(t))) => {
            diag.text_frames += 1;
            t.as_str().to_string()
        }
        Some(Ok(Message::Binary(b))) => {
            diag.binary_frames += 1;
            match std::str::from_utf8(&b) {
                Ok(s) => s.to_string(),
                Err(_) => {
                    diag.malformed_frames += 1;
                    return Incoming::Nothing;
                }
            }
        }
        Some(Ok(Message::Close(frame))) => {
            let (code, reason) =
                frame.map(|f| (u16::from(f.code), f.reason.as_str().to_string())).unwrap_or((1006, String::new()));
            diag.close_code = Some(code);
            return Incoming::Closed(close_error(p, code, &reason));
        }
        Some(Ok(_)) => return Incoming::Nothing,
        Some(Err(e)) => return Incoming::Closed(map_ws_error(p, e)),
        None => {
            return Incoming::Closed(ProviderError::new(p, ProviderErrorKind::Closed, "The live connection closed."))
        }
    };
    if serde_json::from_str::<serde::de::IgnoredAny>(&text).is_err() {
        diag.malformed_frames += 1;
        return Incoming::Nothing;
    }
    diag.note_kind(&text);
    Incoming::Events(protocol.parse(&text))
}

#[derive(Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    pub setup: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts { connect: Duration::from_secs(12), setup: Duration::from_secs(12) }
    }
}

/// Opens the socket, sends the setup and waits for the provider's confirmation. No audio is sent here.
/// Returns the socket and any transcript events that came along with the confirmation.
pub async fn open(
    protocol: &mut dyn LiveProtocol,
    timeouts: Timeouts,
    diag: &mut LiveDiagnostics,
    on_stage: &(dyn Fn(LiveStage) + Send + Sync),
) -> Result<(Ws, Vec<LiveEvent>), ProviderError> {
    let p = protocol.provider();
    let name = display_name(p).to_string();
    let err = |kind, msg: String| ProviderError::new(p, kind, msg);

    diag.enter(LiveStage::Connecting);
    on_stage(LiveStage::Connecting);
    let req = protocol.request()?;
    let uri = req.uri().clone();
    let host = uri.host().unwrap_or_default().to_string();
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("ws") { 80 } else { 443 });
    diag.host = host.clone();
    diag.endpoint = uri.path().to_string();

    let tcp = tokio::time::timeout(timeouts.connect, async {
        let addrs: Vec<_> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|_| {
                err(ProviderErrorKind::Network, format!("Could not find {host} (DNS). Check your internet connection."))
            })?
            .collect();
        tokio::net::TcpStream::connect(addrs.as_slice()).await.map_err(|_| {
            err(
                ProviderErrorKind::Network,
                format!("Could not reach {host}. Check your connection, proxy or firewall."),
            )
        })
    })
    .await
    .map_err(|_| {
        err(ProviderErrorKind::Timeout, format!("{host} did not answer within {} seconds.", timeouts.connect.as_secs()))
    })??;
    let _ = tcp.set_nodelay(true);

    diag.enter(LiveStage::Authenticating);
    on_stage(LiveStage::Authenticating);
    let (mut ws, _) = tokio::time::timeout(timeouts.connect, tokio_tungstenite::client_async_tls(req, tcp))
        .await
        .map_err(|_| {
            err(
                ProviderErrorKind::Timeout,
                format!("{name} did not finish opening the connection within {} seconds.", timeouts.connect.as_secs()),
            )
        })?
        .map_err(|e| map_ws_error(p, e))?;

    diag.enter(LiveStage::SendingSetup);
    on_stage(LiveStage::SendingSetup);
    for m in protocol.setup_messages() {
        // If the server already refused us, its close reason says more than our failed write.
        if let Err(e) = ws.send(Message::Text(m.into())).await {
            if let Ok(Incoming::Closed(reason)) =
                tokio::time::timeout(Duration::from_secs(1), ws.next()).await.map(|m| decode(protocol, diag, m))
            {
                return Err(reason);
            }
            return Err(map_ws_error(p, e));
        }
    }

    diag.enter(LiveStage::AwaitingSetupComplete);
    on_stage(LiveStage::AwaitingSetupComplete);
    let deadline = tokio::time::Instant::now() + timeouts.setup;
    let mut extra = Vec::new();
    loop {
        let msg = match tokio::time::timeout_at(deadline, ws.next()).await {
            Ok(m) => m,
            Err(_) => {
                let _ = tokio::time::timeout(Duration::from_secs(1), ws.close(None)).await;
                let seen = diag.text_frames + diag.binary_frames;
                let detail = if seen == 0 {
                    "It sent no messages.".to_string()
                } else if diag.message_kinds.is_empty() {
                    format!("It sent {seen} message(s) that could not be read.")
                } else {
                    format!("It sent {seen} message(s): {}.", diag.message_kinds.join(", "))
                };
                return Err(err(
                    ProviderErrorKind::SetupTimeout,
                    format!(
                        "{name} accepted the connection but did not confirm the session within {} seconds. {detail}",
                        timeouts.setup.as_secs()
                    ),
                ));
            }
        };
        match decode(protocol, diag, msg) {
            Incoming::Nothing => {}
            Incoming::Closed(mut e) => {
                if e.kind == ProviderErrorKind::Closed {
                    e.message = format!(
                        "The connection closed before setup completed. Check the model and your account's access to it. {}",
                        e.message
                    );
                }
                return Err(e);
            }
            Incoming::Events(evs) => {
                let mut ready = false;
                for ev in evs {
                    match ev {
                        LiveEvent::Ready => ready = true,
                        LiveEvent::Error(mut e) => {
                            let _ = tokio::time::timeout(Duration::from_secs(1), ws.close(None)).await;
                            if e.kind == ProviderErrorKind::BadRequest {
                                e.kind = ProviderErrorKind::SetupRejected;
                            }
                            e.message = format!("{name} rejected the live session: {}", e.message);
                            return Err(e);
                        }
                        other => extra.push(other),
                    }
                }
                if ready {
                    diag.setup_confirmed = true;
                    diag.enter(LiveStage::Ready);
                    on_stage(LiveStage::Ready);
                    return Ok((ws, extra));
                }
            }
        }
    }
}

pub fn map_ws_error(p: &str, e: tokio_tungstenite::tungstenite::Error) -> ProviderError {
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
            "The connection to the live service was interrupted. Check your connection.",
        ),
        E::Tls(_) => ProviderError::new(
            p,
            ProviderErrorKind::Tls,
            "The secure connection (TLS) failed. Check the Windows date and time, and any antivirus or proxy that inspects HTTPS.",
        ),
        E::ConnectionClosed | E::AlreadyClosed => {
            ProviderError::new(p, ProviderErrorKind::Closed, "The live connection closed.")
        }
        _ => ProviderError::new(p, ProviderErrorKind::Network, "Live connection error."),
    }
}

/// Scripted loopback WebSocket servers. They prove how this app reacts to given messages, not that a real
/// provider sends them.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::transcription::gemini::GeminiLive;
    use tokio::net::TcpListener;

    /// Wraps a real protocol but connects to the mock server instead of the provider.
    pub(crate) struct Redirect<P: LiveProtocol>(pub P, pub String);
    impl<P: LiveProtocol> LiveProtocol for Redirect<P> {
        fn provider(&self) -> &'static str {
            self.0.provider()
        }
        fn model(&self) -> &str {
            self.0.model()
        }
        fn sample_rate(&self) -> u32 {
            self.0.sample_rate()
        }
        fn frame_ms(&self) -> u32 {
            self.0.frame_ms()
        }
        fn client_commits(&self) -> bool {
            self.0.client_commits()
        }
        fn request(&self) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, ProviderError> {
            super::super::protocol::build_request(self.provider(), &self.1, &[])
        }
        fn setup_messages(&mut self) -> Vec<String> {
            self.0.setup_messages()
        }
        fn audio_message(&self, pcm: &[u8]) -> Message {
            self.0.audio_message(pcm)
        }
        fn commit_message(&self) -> Option<String> {
            self.0.commit_message()
        }
        fn opening_messages(&self) -> Vec<String> {
            self.0.opening_messages()
        }
        fn pause_messages(&self) -> Vec<String> {
            self.0.pause_messages()
        }
        fn end_messages(&self, pending: bool) -> Vec<String> {
            self.0.end_messages(pending)
        }
        fn parse(&mut self, text: &str) -> Vec<LiveEvent> {
            self.0.parse(text)
        }
        fn can_reconnect(&self) -> bool {
            self.0.can_reconnect()
        }
        fn forget_resume(&mut self) -> bool {
            self.0.forget_resume()
        }
        fn finishes_explicitly(&self) -> bool {
            self.0.finishes_explicitly()
        }
    }

    pub(crate) fn gemini(url: &str) -> Redirect<GeminiLive> {
        Redirect(
            GeminiLive::new("test-key-not-real-000".into(), "gemini-transcribe-live-1".into(), &Default::default()),
            url.to_string(),
        )
    }

    pub(crate) async fn bind() -> (TcpListener, String) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/ws/v1beta.Service?key=SECRETKEY", l.local_addr().unwrap());
        (l, url)
    }

    fn fast() -> Timeouts {
        Timeouts { connect: Duration::from_secs(3), setup: Duration::from_millis(400) }
    }

    /// Accepts one connection, reads the setup, then sends `replies` and waits for the client.
    async fn run(
        replies: Vec<Message>,
    ) -> (Result<(Ws, Vec<LiveEvent>), ProviderError>, LiveDiagnostics, Vec<LiveStage>) {
        let (l, url) = bind().await;
        let server = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(l.accept().await.unwrap().0).await.unwrap();
            let setup = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert!(setup.contains("\"setup\""), "the first message is the setup");
            for r in replies {
                let _ = ws.send(r).await;
            }
            // Nothing but a close may follow before the session is ready.
            while let Some(Ok(m)) = ws.next().await {
                assert!(m.is_close(), "audio must not be sent during the handshake");
            }
        });
        let mut p = gemini(&url);
        let mut diag = LiveDiagnostics::new("gemini", "gemini-transcribe-live-1", "session test (no audio)", 16_000);
        let stages = std::sync::Mutex::new(Vec::new());
        let r = open(&mut p, fast(), &mut diag, &|s| stages.lock().unwrap().push(s)).await;
        let r = match r {
            Ok((mut ws, e)) => {
                let _ = ws.close(None).await;
                Ok((ws, e))
            }
            Err(e) => Err(e),
        };
        let _ = tokio::time::timeout(Duration::from_secs(2), server).await.map(|s| s.unwrap());
        (r, diag, stages.into_inner().unwrap())
    }

    #[tokio::test]
    async fn setup_confirmation_in_a_binary_frame_is_accepted() {
        // Regression: build 7 ignored binary frames and reported "did not confirm the session".
        let (r, diag, stages) = run(vec![Message::Binary(b"{\n  \"setupComplete\": {}\n}\n".to_vec().into())]).await;
        assert!(r.is_ok(), "{:?}", r.err());
        assert!(diag.setup_confirmed);
        assert_eq!((diag.text_frames, diag.binary_frames), (0, 1));
        assert_eq!(
            stages,
            vec![
                LiveStage::Connecting,
                LiveStage::Authenticating,
                LiveStage::SendingSetup,
                LiveStage::AwaitingSetupComplete,
                LiveStage::Ready
            ]
        );
    }

    #[tokio::test]
    async fn setup_confirmation_in_a_text_frame_is_accepted() {
        let (r, diag, _) = run(vec![Message::Text(r#"{"setupComplete":{}}"#.into())]).await;
        assert!(r.is_ok());
        assert_eq!(diag.text_frames, 1);
    }

    #[tokio::test]
    async fn a_missing_confirmation_says_how_far_it_got() {
        let (r, diag, _) = run(vec![]).await;
        let e = r.err().unwrap();
        assert_eq!(e.kind, ProviderErrorKind::SetupTimeout);
        assert!(
            e.message.contains("accepted the connection") && e.message.contains("sent no messages"),
            "{}",
            e.message
        );
        assert_eq!(diag.stage(), LiveStage::AwaitingSetupComplete);

        let (r, diag, _) = run(vec![
            Message::Binary(br#"{"usageMetadata":{"totalTokenCount":1}}"#.to_vec().into()),
            Message::Binary(vec![0xff, 0xfe].into()),
            Message::Text("not json".into()),
        ])
        .await;
        let e = r.err().unwrap();
        assert!(e.message.contains("3 message(s): usageMetadata"), "{}", e.message);
        assert_eq!(diag.malformed_frames, 2);
    }

    #[tokio::test]
    async fn rejections_and_early_closes_show_the_real_reason() {
        use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};
        let close =
            |code: CloseCode, reason: &'static str| Message::Close(Some(CloseFrame { code, reason: reason.into() }));
        let body = br#"{"error":{"code":400,"status":"INVALID_ARGUMENT","message":"Unknown name \"foo\" at 'setup'"}}"#;
        let (r, _, _) = run(vec![Message::Binary(body.to_vec().into())]).await;
        let e = r.err().unwrap();
        assert_eq!(e.kind, ProviderErrorKind::SetupRejected);
        assert!(e.message.contains("rejected the live session") && e.message.contains("Unknown name"), "{}", e.message);

        let (r, diag, _) = run(vec![close(
            CloseCode::Policy,
            "models/gemini-x is not found for API version v1beta, or is not supported for bidiGenerateContent",
        )])
        .await;
        assert_eq!(r.err().unwrap().kind, ProviderErrorKind::ModelUnavailable);
        assert_eq!(diag.close_code, Some(1008));

        let (r, _, _) = run(vec![close(CloseCode::Normal, "")]).await;
        assert!(r.err().unwrap().message.contains("closed before setup completed"));
    }

    #[tokio::test]
    async fn diagnostics_contain_no_secret() {
        let (r, mut diag, _) =
            run(vec![Message::Text(r#"{"error":{"message":"bad key AIzaSyA-not-a-real-key-1234567890"}}"#.into())])
                .await;
        let e = r.err().unwrap();
        diag.fail(e.kind.as_str(), &e.message);
        let report = diag.report("1.1.0", "10.0.19045");
        assert!(!report.contains("SECRETKEY") && !report.contains("AIza") && !report.contains("key="), "{report}");
        for needed in ["gemini-transcribe-live-1", "127.0.0.1/ws/v1beta.Service", "16000 Hz", "waiting for the setup"] {
            assert!(report.contains(needed), "missing {needed}: {report}");
        }
    }

    #[test]
    fn message_kinds_are_names_only() {
        assert_eq!(
            message_kinds(r#"{"serverContent":{"inputTranscription":{"text":"secret words"}}}"#),
            ["serverContent"]
        );
        assert_eq!(message_kinds(r#"{"type":"session.updated","x":1}"#), ["session.updated"]);
        assert_eq!(message_kinds(r#"{"header":{"event":"task-started"}}"#), ["task-started"]);
        assert!(message_kinds("[1]").is_empty());
    }
}
