//! Shared HTTP client and helpers. Requests go only to fixed, known provider hosts.

use std::sync::OnceLock;
use std::time::Duration;

use super::types::ProviderError;

pub const OPENAI_BASE: &str = "https://api.openai.com/v1";
pub const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
pub const ANTHROPIC_BASE: &str = "https://api.anthropic.com/v1";

pub fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let builder = reqwest::Client::builder();
        #[cfg(target_os = "android")]
        let builder = builder.use_preconfigured_tls(android_tls());
        builder
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(60))
            .user_agent(format!("Voiscription/{}", crate::APP_VERSION))
            .build()
            .expect("HTTP client")
    })
}

/// TLS for Android: rustls with Mozilla's root certificates. Certificates and host names are fully checked.
// ring has no post-quantum key exchange; aws-lc-rs has, but needs cmake to build for Android.
#[cfg(target_os = "android")]
#[allow(deprecated)]
fn android_tls() -> rustls::ClientConfig {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    config
}

/// Sends a request and returns the body as text, mapping HTTP errors to `ProviderError`.
pub async fn send_text(provider: &str, req: reqwest::RequestBuilder) -> Result<String, ProviderError> {
    let resp = req.send().await.map_err(|e| ProviderError::from_reqwest(provider, &e))?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| ProviderError::from_reqwest(provider, &e))?;
    if !(200..300).contains(&status) {
        return Err(ProviderError::from_status(provider, status, &body));
    }
    Ok(body)
}

pub async fn send_json(provider: &str, req: reqwest::RequestBuilder) -> Result<serde_json::Value, ProviderError> {
    let body = send_text(provider, req).await?;
    serde_json::from_str(&body).map_err(|_| ProviderError::malformed(provider, "invalid JSON"))
}

/// Retries transient failures (429 rate limit, 5xx, timeouts, network) with exponential
/// backoff. Never retries auth, quota or bad-request errors.
pub async fn with_retries<T, F, Fut>(attempts: u32, mut op: F) -> Result<T, ProviderError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, ProviderError>>,
{
    let mut delay = Duration::from_millis(800);
    let mut last = None;
    for i in 0..attempts.max(1) {
        match op().await {
            Ok(v) => return Ok(v),
            Err(e) if e.retryable() && i + 1 < attempts => {
                tracing::info!("transient provider error ({}), retrying", e.kind.as_str());
                tokio::time::sleep(delay).await;
                delay *= 2;
                last = Some(e);
            }
            Err(e) => return Err(e),
        }
    }
    Err(last.expect("at least one attempt"))
}

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    /// Uses this app may offer the model for: "live", "file", "text". Empty = unclassified, never offered.
    pub uses: Vec<&'static str>,
    /// The provider listed a price of zero.
    pub free: bool,
}

/// Loopback mock-server tests of the real request path (reqwest → status/body mapping → retries).
/// They prove error handling against canned responses only, not that a real provider behaves this way.
#[cfg(test)]
pub(super) mod mock_server_tests {
    use super::*;
    use crate::transcription::types::ProviderErrorKind;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Serves the canned (status, body) responses in order, one per connection. Returns the base URL and a
    /// counter of requests received.
    pub fn serve(responses: Vec<(u16, &'static str)>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        std::thread::spawn(move || {
            for (status, body) in responses {
                let Ok((mut s, _)) = listener.accept() else { return };
                let mut buf = [0u8; 4096];
                let mut req = Vec::new();
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let whole = |req: &[u8]| {
                    let end = req.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
                    let head = String::from_utf8_lossy(&req[..end]).to_lowercase();
                    if head.contains("transfer-encoding: chunked") {
                        return Some(req.ends_with(b"0\r\n\r\n"));
                    }
                    let len = head.split("content-length: ").nth(1).and_then(|l| l.lines().next()?.parse().ok());
                    Some(req.len() >= end + len.unwrap_or(0))
                };
                while whole(&req) != Some(true) {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                h.fetch_add(1, Ordering::SeqCst);
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        (url, hits)
    }

    #[tokio::test]
    async fn maps_success_auth_and_malformed_responses() {
        let (url, _) = serve(vec![
            (200, r#"{"data":[{"id":"m1"}]}"#),
            (401, r#"{"error":{"message":"Incorrect API key provided: sk-test-1234567890abcdef."}}"#),
            (200, "not json"),
        ]);
        let ok = send_json("openai", client().get(format!("{url}/models"))).await.unwrap();
        assert_eq!(ok["data"][0]["id"], "m1");
        let e = send_json("openai", client().get(format!("{url}/models"))).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Auth);
        assert!(!e.message.contains("sk-test"), "keys never reach the UI or logs: {}", e.message);
        let e = send_json("openai", client().get(format!("{url}/models"))).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Malformed);
    }

    #[tokio::test]
    async fn retries_server_errors_but_never_quota() {
        let (url, hits) = serve(vec![(503, "{}"), (200, r#"{"ok":true}"#)]);
        let u = url.clone();
        let v = with_retries(3, || send_json("gemini", client().get(format!("{u}/x")))).await.unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(hits.load(Ordering::SeqCst), 2, "one retry after the 503");

        let (url, hits) = serve(vec![(429, r#"{"error":{"message":"You exceeded your current quota"}}"#), (200, "{}")]);
        let e = with_retries(3, || send_json("openai", client().get(format!("{url}/x")))).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Quota);
        assert_eq!(hits.load(Ordering::SeqCst), 1, "quota errors are not retried");
    }

    #[tokio::test]
    async fn connection_refused_is_a_network_error() {
        // Bind then drop to get a port with nothing listening.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = send_text("anthropic", client().get(format!("http://127.0.0.1:{port}/"))).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Network);
    }
}
