//! Live (WebSocket) transcription protocol abstraction. Each provider translates between
//! the shared session loop and its own wire format; message shapes stay in the provider file.

use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::Request;

use super::types::{ProviderError, ProviderErrorKind};

#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    /// Session configured; audio may be sent.
    Ready,
    /// Mutable, not-yet-final text for an utterance (full current text, not a delta).
    Partial { item_id: String, text: String },
    /// Provider acknowledged a committed utterance (fixes ordering).
    Committed { item_id: String },
    /// Final text for an utterance. Emitted once per item.
    Final { item_id: String, text: String },
    /// The provider will close this connection soon; reconnect/resume if supported.
    GoAway,
    /// Non-fatal provider warning (e.g. one utterance failed).
    Warning(String),
    /// Fatal error.
    Error(ProviderError),
}

pub trait LiveProtocol: Send + Sync {
    fn provider(&self) -> &'static str;
    fn model(&self) -> &str;
    /// PCM16 sample rate this provider expects.
    fn sample_rate(&self) -> u32;
    fn frame_ms(&self) -> u32;
    /// Whether the client must commit utterances itself (VAD-driven).
    fn client_commits(&self) -> bool;
    fn request(&self) -> Result<Request<()>, ProviderError>;
    fn setup_messages(&self) -> Vec<String>;
    fn audio_message(&self, pcm16: &[u8]) -> String;
    fn commit_message(&self) -> Option<String>;
    /// Sent once when the microphone stops. `pending_speech` = speech since the last commit.
    fn end_messages(&self, pending_speech: bool) -> Vec<String>;
    /// Parses one server text message.
    fn parse(&mut self, text: &str) -> Vec<LiveEvent>;
    /// Whether a dropped connection can be resumed (after GoAway).
    fn can_resume(&self) -> bool {
        false
    }
}

pub fn build_request(provider: &str, url: &str, headers: &[(&str, String)]) -> Result<Request<()>, ProviderError> {
    let mut req = url
        .into_client_request()
        .map_err(|_| ProviderError::new(provider, ProviderErrorKind::BadRequest, "invalid live endpoint URL"))?;
    for (k, v) in headers {
        let value = v.parse().map_err(|_| {
            ProviderError::new(provider, ProviderErrorKind::Auth, "the API key contains invalid characters")
        })?;
        let name = tokio_tungstenite::tungstenite::http::HeaderName::from_bytes(k.as_bytes())
            .map_err(|_| ProviderError::new(provider, ProviderErrorKind::BadRequest, "invalid header"))?;
        req.headers_mut().insert(name, value);
    }
    Ok(req)
}

/// Maps WebSocket close codes to error kinds (1008 policy/auth, 1011 internal/quota).
pub fn close_error(provider: &str, code: u16, reason: &str) -> ProviderError {
    let reason = super::types::scrub(&reason.chars().take(200).collect::<String>());
    let lower = reason.to_lowercase();
    let kind = match code {
        1008 if lower.contains("quota") => ProviderErrorKind::Quota,
        1008 => ProviderErrorKind::Auth,
        1011 if lower.contains("quota") => ProviderErrorKind::Quota,
        1011 if lower.contains("rate limit") || lower.contains("resource_exhausted") => ProviderErrorKind::RateLimited,
        1011 => ProviderErrorKind::Server,
        1007 => ProviderErrorKind::BadRequest,
        _ => ProviderErrorKind::Closed,
    };
    let msg = if reason.is_empty() {
        format!("The live connection closed (code {code}).")
    } else {
        format!("The live connection closed (code {code}): {reason}")
    };
    ProviderError::new(provider, kind, msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_codes_map_to_distinct_kinds() {
        assert_eq!(close_error("gemini", 1008, "API key not valid").kind, ProviderErrorKind::Auth);
        assert_eq!(close_error("gemini", 1008, "Quota exceeded").kind, ProviderErrorKind::Quota);
        assert_eq!(close_error("gemini", 1011, "You exceeded your current quota").kind, ProviderErrorKind::Quota);
        assert_eq!(close_error("gemini", 1011, "Rate limit exceeded").kind, ProviderErrorKind::RateLimited);
        assert_eq!(close_error("gemini", 1011, "Internal error").kind, ProviderErrorKind::Server);
        assert_eq!(close_error("openai", 1007, "invalid payload").kind, ProviderErrorKind::BadRequest);
        let e = close_error("gemini", 1000, "");
        assert_eq!(e.kind, ProviderErrorKind::Closed);
        assert_eq!(e.message, "The live connection closed (code 1000).");
        let long = close_error("gemini", 1008, &format!("key AIzaSyA-not-a-real-key-1234567890 {}", "x".repeat(500)));
        assert!(!long.message.contains("AIza"), "keys are scrubbed: {}", long.message);
        assert!(long.message.len() < 300, "the reason is bounded");
    }
}
