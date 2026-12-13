//! Provider-neutral types. Providers only claim capabilities they actually have.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderErrorKind {
    NotConfigured,
    Auth,
    Forbidden,
    BadRequest,
    PayloadTooLarge,
    RateLimited,
    Quota,
    ModelUnavailable,
    Server,
    Timeout,
    Network,
    Malformed,
    Closed,
    Refused,
    /// The TLS handshake failed.
    Tls,
    /// The connection opened but the provider never confirmed the session.
    SetupTimeout,
    /// The provider refused the session setup.
    SetupRejected,
    /// The provider ended the session (inactivity or lifetime limit).
    SessionExpired,
}

impl ProviderErrorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Auth => "auth",
            Self::Forbidden => "forbidden",
            Self::BadRequest => "bad_request",
            Self::PayloadTooLarge => "payload_too_large",
            Self::RateLimited => "rate_limited",
            Self::Quota => "quota",
            Self::ModelUnavailable => "model_unavailable",
            Self::Server => "server",
            Self::Timeout => "timeout",
            Self::Network => "network",
            Self::Malformed => "malformed",
            Self::Closed => "closed",
            Self::Refused => "refused",
            Self::Tls => "tls",
            Self::SetupTimeout => "setup_timeout",
            Self::SetupRejected => "setup_rejected",
            Self::SessionExpired => "session_expired",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderError {
    pub provider: String,
    pub kind: ProviderErrorKind,
    /// Human readable, secret-free. Provider messages are truncated and keys scrubbed.
    pub message: String,
    /// How long the provider asks to wait after a limit was reached, if it says so.
    pub wait: Option<std::time::Duration>,
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", display_name(&self.provider), self.message)
    }
}

impl std::error::Error for ProviderError {}

pub fn display_name(provider: &str) -> &str {
    match provider {
        "openai" => "OpenAI",
        "chatgpt" => "ChatGPT",
        "gemini" => "Google Gemini",
        "anthropic" => "Anthropic Claude",
        "qwen" => "Qwen Cloud",
        "groq" => "Groq",
        "openrouter" => "OpenRouter",
        "huggingface" => "Hugging Face",
        "cloudflare" => "Cloudflare Workers AI",
        "local" => "Local speech engine",
        other => other,
    }
}

impl ProviderError {
    pub fn new(provider: &str, kind: ProviderErrorKind, message: impl Into<String>) -> Self {
        ProviderError { provider: provider.to_string(), kind, message: message.into(), wait: None }
    }

    pub fn not_configured(provider: &str) -> Self {
        Self::new(
            provider,
            ProviderErrorKind::NotConfigured,
            "No API key saved. Add one under AI Providers, then test the connection.",
        )
    }

    /// Transient failures worth a limited retry with backoff. Auth/quota/bad request never are.
    pub fn retryable(&self) -> bool {
        matches!(
            self.kind,
            ProviderErrorKind::RateLimited
                | ProviderErrorKind::Server
                | ProviderErrorKind::Timeout
                | ProviderErrorKind::Network
        )
    }

    /// Maps an HTTP status + body to a distinct error kind (401, 403, 404, 413, 429, 5xx ...).
    pub fn from_status(provider: &str, status: u16, body: &str) -> Self {
        let detail = extract_message(body);
        let lower = detail.to_lowercase();
        let (kind, prefix) = match status {
            400 if lower.contains("api key") || lower.contains("api_key") || lower.contains("authentication") => {
                (ProviderErrorKind::Auth, "The API key was rejected")
            }
            400 | 422 => (ProviderErrorKind::BadRequest, "The provider rejected the request"),
            402 => (ProviderErrorKind::Quota, "The provider account has no credit left (402)"),
            401 => (ProviderErrorKind::Auth, "The API key was rejected (401). Check or replace the key"),
            403 => (
                ProviderErrorKind::Forbidden,
                "Access denied (403): this key/account cannot use this model or endpoint",
            ),
            404 => (ProviderErrorKind::ModelUnavailable, "Model or endpoint not found (404). Check the model ID"),
            408 => (ProviderErrorKind::Timeout, "The provider timed out"),
            413 => (ProviderErrorKind::PayloadTooLarge, "The audio is too large for this provider (413)"),
            429 if ["quota", "billing", "insufficient", "daily free allocation"].iter().any(|w| lower.contains(w)) => {
                (ProviderErrorKind::Quota, "Quota or billing limit reached (429)")
            }
            429 => (ProviderErrorKind::RateLimited, "Rate limited by the provider (429). Wait and retry"),
            500..=599 => (ProviderErrorKind::Server, "The provider had a server problem"),
            _ => (ProviderErrorKind::BadRequest, "Unexpected response from the provider"),
        };
        let message = if detail.is_empty() { format!("{prefix}.") } else { format!("{prefix}: {detail}") };
        let wait = if status == 429 { wait_of(body) } else { None };
        ProviderError { wait, ..ProviderError::new(provider, kind, message) }
    }

    pub fn from_reqwest(provider: &str, e: &reqwest::Error) -> Self {
        if e.is_timeout() {
            ProviderError::new(
                provider,
                ProviderErrorKind::Timeout,
                "The request timed out. Check your connection and try again.",
            )
        } else if e.is_connect() {
            ProviderError::new(
                provider,
                ProviderErrorKind::Network,
                "Could not reach the provider. Check your internet connection.",
            )
        } else if e.is_decode() {
            ProviderError::new(provider, ProviderErrorKind::Malformed, "The provider returned an unreadable response.")
        } else {
            // reqwest errors can include the URL; strip query strings (Gemini keys travel there on WS only,
            // but be defensive) by not echoing the error text verbatim.
            ProviderError::new(provider, ProviderErrorKind::Network, "Network error while talking to the provider.")
        }
    }

    pub fn malformed(provider: &str, what: &str) -> Self {
        ProviderError::new(provider, ProviderErrorKind::Malformed, format!("Unexpected response format ({what})."))
    }
}

/// Gemini names the limit ("…PerDay…") and a delay such as "35s". A daily limit is tried again every half hour.
fn wait_of(body: &str) -> Option<std::time::Duration> {
    if body.contains("PerDay") || body.to_lowercase().contains("per day") {
        return Some(std::time::Duration::from_secs(1800));
    }
    let after = &body[body.find("\"retryDelay\"")? + 12..];
    let number: String = after.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    number.parse().ok().map(|s: u64| std::time::Duration::from_secs(s.clamp(5, 600)))
}

/// Pulls `error.message` (OpenAI / Gemini / Anthropic all use this shape) from a JSON body,
/// truncates it and scrubs anything that looks like a key.
pub fn extract_message(body: &str) -> String {
    let msg = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| {
                    e.get("message").and_then(|m| m.as_str()).map(String::from).or_else(|| e.as_str().map(String::from))
                })
                .or_else(|| v.get("message").and_then(|m| m.as_str()).map(String::from))
                // Cloudflare: a list of errors.
                .or_else(|| v["errors"][0]["message"].as_str().map(String::from))
        })
        .unwrap_or_default();
    scrub(&msg.chars().take(300).collect::<String>())
}

/// Removes key-like tokens (sk-..., AIza..., long opaque strings) from text shown to users/logs.
/// Whitespace is kept as it was; any word that looks like a secret is replaced as a whole.
pub fn scrub(s: &str) -> String {
    fn looks_secret(w: &str) -> bool {
        // Ignore wrapping punctuation such as quotes, brackets or a trailing full stop.
        let t = w.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        let lower = w.to_ascii_lowercase();
        t.starts_with("sk-")
            || t.starts_with("sk_")
            || t.starts_with("gsk_")
            || t.starts_with("hf_")
            // A key the provider has masked itself still shows its ends.
            || w.contains("***")
            || w.contains("AIza")
            || lower.contains("key=")
            || lower.contains("token=")
            || (t.len() >= 32 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    }
    let mut out = String::with_capacity(s.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(if looks_secret(word) { "[redacted]" } else { word });
            word.clear();
        }
    };
    for c in s.chars() {
        if c.is_whitespace() {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

#[derive(Debug, Clone, Default)]
pub struct FileTranscription {
    pub text: String,
    /// Segments with real provider timestamps (relative to the submitted audio), if returned.
    pub segments: Vec<TimedSegment>,
    pub language: Option<String>,
    /// Who said what, when the provider was asked to tell the voices apart.
    pub turns: Vec<super::speakers::Turn>,
}

#[derive(Debug, Clone)]
pub struct TimedSegment {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TranscriptionOptions {
    /// The only expected language. `None`: detect it, or several are expected (see `languages`).
    pub language: Option<String>,
    /// Every expected language, for providers that accept several.
    pub languages: Vec<String>,
    pub vocabulary: Vec<String>,
    /// Write every language in English letters, for providers that can be told.
    pub latin: bool,
}

impl TranscriptionOptions {
    /// `languages` is the setting: empty (automatic) or codes separated by commas, e.g. "hi-IN, en-IN".
    pub fn new(languages: &str, vocabulary: Vec<String>) -> Self {
        let languages = split_languages(languages);
        let language = if languages.len() == 1 { languages.first().cloned() } else { None };
        Self { language, languages, vocabulary, latin: false }
    }

    /// ISO 639-1 codes without region, each once.
    pub fn short_languages(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for l in &self.languages {
            let code = l.split('-').next().unwrap_or(l).to_lowercase();
            if !out.contains(&code) {
                out.push(code);
            }
        }
        out
    }
}

/// Up to five valid-looking language codes.
pub fn split_languages(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for code in s.split([',', ';', ' ']).map(|c| c.trim().replace('_', "-")) {
        let valid = (2..=12).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if valid && !out.contains(&code) && out.len() < 5 {
            out.push(code);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_languages_can_be_expected() {
        let o = TranscriptionOptions::new("", vec![]);
        assert!(o.language.is_none() && o.languages.is_empty());
        let o = TranscriptionOptions::new("hi_IN", vec![]);
        assert_eq!(o.language.as_deref(), Some("hi-IN"));
        let o = TranscriptionOptions::new(" hi-IN, en-IN;en-US  !! hi-IN", vec![]);
        assert_eq!(o.languages, ["hi-IN", "en-IN", "en-US"]);
        assert!(o.language.is_none(), "providers that take one language detect it instead");
        assert_eq!(o.short_languages(), ["hi", "en"]);
    }

    #[test]
    fn classifies_statuses() {
        assert_eq!(ProviderError::from_status("openai", 401, "{}").kind, ProviderErrorKind::Auth);
        assert_eq!(ProviderError::from_status("openrouter", 402, "{}").kind, ProviderErrorKind::Quota);
        assert_eq!(ProviderError::from_status("openai", 403, "{}").kind, ProviderErrorKind::Forbidden);
        assert_eq!(ProviderError::from_status("openai", 413, "").kind, ProviderErrorKind::PayloadTooLarge);
        let q = ProviderError::from_status("openai", 429, r#"{"error":{"message":"You exceeded your current quota"}}"#);
        assert_eq!(q.kind, ProviderErrorKind::Quota);
        assert!(!q.retryable());
        assert_eq!(q.wait, None);
        let secs = |body| ProviderError::from_status("gemini", 429, body).wait.map(|w| w.as_secs());
        assert_eq!(secs(r#"{"error":{"message":"x","details":[{"retryDelay": "35.4s"}]}}"#), Some(35));
        let daily = r#"{"error":{"details":[{"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier"},{"retryDelay":"7s"}]}}"#;
        assert_eq!(secs(daily), Some(1800));
        let r = ProviderError::from_status("openai", 429, r#"{"error":{"message":"Rate limit reached"}}"#);
        assert_eq!(r.kind, ProviderErrorKind::RateLimited);
        assert!(r.retryable());
        assert_eq!(ProviderError::from_status("gemini", 503, "").kind, ProviderErrorKind::Server);
        let g = ProviderError::from_status(
            "gemini",
            400,
            r#"{"error":{"message":"API key not valid. Please pass a valid API key."}}"#,
        );
        assert_eq!(g.kind, ProviderErrorKind::Auth);
    }

    #[test]
    fn scrubs_keys_from_messages() {
        let m = extract_message(r#"{"error":{"message":"Incorrect API key provided: sk-abc123def456. Check it."}}"#);
        assert!(!m.contains("sk-abc"), "{m}");
        assert!(scrub("key AIzaSyA1234567890 bad").contains("[redacted]"));
        assert_eq!(scrub("plain words only"), "plain words only");
        // Wrapped in punctuation, inside a URL query, or after a newline: still removed.
        assert_eq!(scrub("Invalid key: \"sk-proj-abc123def456\"."), "Invalid key: [redacted]");
        assert_eq!(scrub("(sk-ant-xyz)"), "[redacted]");
        assert!(!scrub("wss://host/path?key=AIzaSyFAKE123&x=1 failed").contains("AIza"));
        assert_eq!(scrub("line one\nsk-abc line two"), "line one\n[redacted] line two");
        assert_eq!(scrub("bad gsk_abc123"), "bad [redacted]");
        // Ordinary words that merely contain the letters stay.
        assert_eq!(scrub("a task-based desk-top workflow"), "a task-based desk-top workflow");
    }
}
