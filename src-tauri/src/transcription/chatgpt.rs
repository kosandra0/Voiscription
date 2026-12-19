//! "Continue with ChatGPT": uses the user's own ChatGPT plan for the text features, through OpenAI's official sign-in
//! for open-source apps (https://developers.openai.com/siwc/token-sharing-open-source, a preview, read 2026-12-12).
//!
//! The user signs in on OpenAI's page in their own browser; the app never sees the password. The browser returns a
//! one-time code to an address on this PC, protected by `state`, `nonce` and PKCE. Only the refresh token is kept, in
//! Windows Credential Manager; the access token (one hour) stays in memory. This way takes text only: OpenAI does not
//! offer audio or transcription through a ChatGPT plan.

use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex, Notify};
use url::Url;

use super::http::{client, send_json, ModelInfo, OPENAI_BASE};
use super::types::{extract_message, ProviderError, ProviderErrorKind};
use crate::error::AppResult;
use crate::security;

pub const ID: &str = "chatgpt";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const DISCOVERY: &str = "https://auth.openai.com/.well-known/openid-configuration";
const ISSUER: &str = "https://auth.openai.com";
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// The client id of an app that signs in for the first time; OpenAI answers with one of its own.
const FIRST_CLIENT: &str = "dynamic_agent_client";
const CALLBACK: &str = "/auth/callback";
const SIGN_IN_TIME: Duration = Duration::from_secs(300);

/// What is kept in Windows Credential Manager.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
struct Session {
    /// A random number for this PC, made once.
    host: String,
    client: String,
    refresh: String,
}

/// The access token and when it ends. The lock also makes sure that only one refresh runs: each refresh token works once.
static ACCESS: Mutex<Option<(String, Instant)>> = Mutex::const_new(None);
static CANCEL: Notify = Notify::const_new();

fn load() -> AppResult<Session> {
    Ok(security::read_long(ID)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

fn save(s: &Session) -> AppResult<()> {
    security::store_long(ID, &serde_json::to_string(s).unwrap_or_default())
}

pub fn signed_in() -> bool {
    load().is_ok_and(|s| !s.refresh.is_empty())
}

fn err(kind: ProviderErrorKind, message: &str) -> ProviderError {
    ProviderError::new(ID, kind, message)
}

fn ended() -> ProviderError {
    err(ProviderErrorKind::Auth, "Your ChatGPT sign-in has ended. Sign in again under AI Providers.")
}

/// 256 random bits from the operating system, safe in an address.
fn random() -> String {
    let mut h = Sha256::new();
    for _ in 0..3 {
        h.update(uuid::Uuid::new_v4().as_bytes());
    }
    URL_SAFE_NO_PAD.encode(h.finalize())
}

struct Attempt {
    state: String,
    nonce: String,
    verifier: String,
    redirect: String,
}

fn authorize_url(a: &Attempt, s: &Session) -> String {
    let mut url = Url::parse(AUTHORIZE).expect("fixed address");
    let first = s.client.is_empty();
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", if first { FIRST_CLIENT } else { &s.client })
            .append_pair("redirect_uri", &a.redirect)
            .append_pair("scope", SCOPE)
            .append_pair("resource", OPENAI_BASE)
            .append_pair("state", &a.state)
            .append_pair("nonce", &a.nonce)
            .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(Sha256::digest(a.verifier.as_bytes())))
            .append_pair("code_challenge_method", "S256")
            .append_pair("ext_agent_host_id", &s.host);
        if first {
            q.append_pair("agent_name_hint", "Voiscription");
        }
    }
    url.into()
}

#[derive(Debug, PartialEq)]
enum Reply {
    /// Not the answer we wait for: another page, an icon, or a request with a wrong `state`.
    Other,
    Refused,
    Code {
        code: String,
        client: Option<String>,
    },
}

/// Reads the first line of the browser's request.
fn read_reply(line: &str, state: &str) -> Reply {
    let mut words = line.split(' ');
    let (Some("GET"), Some(path)) = (words.next(), words.next()) else { return Reply::Other };
    let Ok(url) = Url::parse("http://127.0.0.1").and_then(|u| u.join(path)) else { return Reply::Other };
    let get = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    if url.path() != CALLBACK || get("state").as_deref() != Some(state) {
        return Reply::Other;
    }
    match get("code") {
        Some(code) if get("error").is_none() && !code.is_empty() => Reply::Code { code, client: get("client_id") },
        _ => Reply::Refused,
    }
}

/// What the small server on this PC needs to know about one sign-in.
#[derive(Clone)]
struct Door {
    state: String,
    /// A path nobody can guess, which forwards to OpenAI's page. Explorer, which opens the browser when the app runs as
    /// administrator, cuts addresses after about 260 characters, and OpenAI's is longer.
    start: String,
    forward: String,
}

async fn serve(mut stream: TcpStream, door: Door, found: mpsc::Sender<Reply>) {
    let mut buf = Vec::new();
    let mut part = [0u8; 2048];
    let read = async {
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16_384 {
            match stream.read(&mut part).await {
                Ok(n) if n > 0 => buf.extend_from_slice(&part[..n]),
                _ => break,
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(20), read).await.is_err() {
        return;
    }
    let text = String::from_utf8_lossy(&buf);
    let line = text.lines().next().unwrap_or("");
    if line.split(' ').nth(1) == Some(door.start.as_str()) {
        let answer = format!(
            "HTTP/1.1 302 Found\r\nLocation: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
             Content-Length: 0\r\nConnection: close\r\n\r\n",
            door.forward
        );
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.shutdown().await;
        return;
    }
    let reply = read_reply(line, &door.state);
    let (status, title, message) = match reply {
        Reply::Other => ("404 Not Found", "Nothing here", ""),
        Reply::Refused => ("200 OK", "Not signed in", "You can close this tab and return to Voiscription."),
        Reply::Code { .. } => ("200 OK", "Almost done", "You can close this tab. Voiscription finishes the sign-in."),
    };
    // On a phone, one tap leads back to the app.
    let back = if cfg!(target_os = "android") && reply != Reply::Other {
        "<p><a href=\"com.voiscrption.app://auth\">Open Voiscription</a></p>"
    } else {
        ""
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Voiscription</title><style>body{{font:16px system-ui;display:grid;\
         place-content:center;height:90vh;text-align:center;color-scheme:light dark}}</style><h1>{title}</h1><p>{message}</p>{back}"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        page.len()
    );
    let _ = stream.write_all(format!("{head}{page}").as_bytes()).await;
    let _ = stream.shutdown().await;
    if reply != Reply::Other {
        let _ = found.send(reply).await;
    }
}

/// Forwards the browser to OpenAI and waits for it to come back with the answer.
async fn wait_for_browser(listener: TcpListener, door: &Door) -> Reply {
    let (tx, mut rx) = mpsc::channel(1);
    loop {
        tokio::select! {
            Some(reply) = rx.recv() => return reply,
            // Browsers also open connections they do not use, so each one has its own task.
            Ok((stream, _)) = listener.accept() => { tokio::spawn(serve(stream, door.clone(), tx.clone())); }
        }
    }
}

/// Stops waiting for the browser.
pub fn cancel_sign_in() {
    CANCEL.notify_waiters();
}

/// The whole sign-in. `open` shows the address in the user's browser.
pub async fn sign_in(open: impl FnOnce(&str) -> AppResult<()>) -> AppResult<()> {
    // A second click starts again.
    cancel_sign_in();
    let mut session = load()?;
    if session.host.is_empty() {
        session.host = format!("urn:uuid:{}", uuid::Uuid::new_v4());
        save(&session)?;
    }
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let attempt = Attempt {
        state: random(),
        nonce: random(),
        verifier: random(),
        redirect: format!("http://127.0.0.1:{}{CALLBACK}", port),
    };
    let door = Door {
        state: attempt.state.clone(),
        start: format!("/start/{}", random()),
        forward: authorize_url(&attempt, &session),
    };
    // Until the sign-in is complete: Android pauses apps that are behind the browser.
    let _awake = crate::phone::StayAwake::start();
    open(&format!("http://127.0.0.1:{port}{}", door.start))?;
    let reply = tokio::select! {
        r = wait_for_browser(listener, &door) => r,
        _ = CANCEL.notified() => return Err(err(ProviderErrorKind::Auth, "Sign-in cancelled.").into()),
        _ = tokio::time::sleep(SIGN_IN_TIME) => {
            return Err(err(ProviderErrorKind::Timeout, "No answer from the browser within five minutes. Try again.").into())
        }
    };
    let Reply::Code { code, client: issued } = reply else {
        return Err(err(ProviderErrorKind::Auth, "ChatGPT did not allow the sign-in, or you declined it.").into());
    };
    match issued {
        Some(id) if session.client.is_empty() && id != FIRST_CLIENT && !id.is_empty() => session.client = id,
        Some(id) if id == session.client => {}
        None if !session.client.is_empty() => {}
        _ => return Err(err(ProviderErrorKind::Auth, "OpenAI did not complete the registration. Try again.").into()),
    }
    let v = send_json(
        ID,
        client().post(TOKEN).timeout(Duration::from_secs(30)).header("Content-Type", FORM).body(form(&[
            ("grant_type", "authorization_code"),
            ("client_id", &session.client),
            ("code", &code),
            ("code_verifier", &attempt.verifier),
            ("redirect_uri", &attempt.redirect),
            ("resource", OPENAI_BASE),
        ])),
    )
    .await
    .map_err(|e| err(e.kind, "OpenAI did not accept the sign-in. Try again."))?;
    check_identity(&v, &session.client, &attempt.nonce, chrono::Utc::now().timestamp())?;
    if !v["scope"].as_str().unwrap_or_default().split(' ').any(|s| s == PLAN_SCOPE) {
        let m = "You signed in, but did not allow the use of your ChatGPT plan. Sign in again and allow it.";
        return Err(err(ProviderErrorKind::Forbidden, m).into());
    }
    let mut access = ACCESS.lock().await;
    *access = Some(keep(&v, &mut session)?);
    tracing::info!("chatgpt: signed in");
    Ok(())
}

const FORM: &str = "application/x-www-form-urlencoded";

fn form(fields: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish()
}

/// Checks who the token is for. It came straight from OpenAI over a checked TLS connection, which stands in for the
/// signature (OpenID Connect Core 3.1.3.7, point 6).
fn check_identity(v: &Value, client_id: &str, nonce: &str, now: i64) -> Result<(), ProviderError> {
    let claims: Option<Value> = v["id_token"]
        .as_str()
        .and_then(|t| t.split('.').nth(1))
        .and_then(|p| URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok())
        .and_then(|b| serde_json::from_slice(&b).ok());
    let ok = claims.is_some_and(|c| {
        let aud = &c["aud"];
        c["iss"].as_str().is_some_and(|i| i.trim_end_matches('/') == ISSUER)
            && (aud == client_id || aud.as_array().is_some_and(|a| a.iter().any(|x| x == client_id)))
            && c["nonce"] == nonce
            && c["exp"].as_i64().is_some_and(|e| e > now - 60)
    });
    if ok {
        Ok(())
    } else {
        Err(err(ProviderErrorKind::Auth, "The answer to the sign-in could not be verified. Try again."))
    }
}

/// Stores the new refresh token and returns the access token with its end, a minute early.
fn keep(v: &Value, session: &mut Session) -> AppResult<(String, Instant)> {
    let token = v["access_token"].as_str().ok_or_else(|| ProviderError::malformed(ID, "no access token"))?;
    match v["refresh_token"].as_str() {
        Some(r) => session.refresh = r.to_string(),
        None if session.refresh.is_empty() => return Err(ProviderError::malformed(ID, "no refresh token").into()),
        None => {}
    }
    save(session)?;
    let seconds = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
    Ok((token.to_string(), Instant::now() + Duration::from_secs(seconds)))
}

/// Codes that end a sign-in. Anything else may pass, so the sign-in is kept.
fn sign_in_is_over(body: &str) -> bool {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    let code = v["error"].as_str().or(v["error"]["code"].as_str()).or(v["code"].as_str()).unwrap_or_default();
    [
        "invalid_grant",
        "invalid_refresh_token",
        "token_expired",
        "refresh_token_expired",
        "refresh_token_invalidated",
        "refresh_token_reused",
    ]
    .contains(&code)
}

/// A valid access token. `refused`: one the server did not take although it should still be valid.
async fn access(refused: Option<&str>) -> Result<String, ProviderError> {
    let mut held = ACCESS.lock().await;
    if let Some((token, end)) = held.as_ref() {
        if *end > Instant::now() && Some(token.as_str()) != refused {
            return Ok(token.clone());
        }
    }
    let store = |_| err(ProviderErrorKind::Auth, "The ChatGPT sign-in could not be read or saved on this PC.");
    let mut session = load().map_err(store)?;
    if session.refresh.is_empty() {
        return Err(err(ProviderErrorKind::NotConfigured, "Sign in with ChatGPT under AI Providers first."));
    }
    let resp = client()
        .post(TOKEN)
        .timeout(Duration::from_secs(20))
        .header("Content-Type", FORM)
        .body(form(&[
            ("grant_type", "refresh_token"),
            ("client_id", &session.client),
            ("refresh_token", &session.refresh),
            ("resource", OPENAI_BASE),
        ]))
        .send()
        .await
        .map_err(|e| ProviderError::from_reqwest(ID, &e))?;
    let ok = resp.status().is_success();
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| ProviderError::from_reqwest(ID, &e))?;
    if !ok {
        *held = None;
        if sign_in_is_over(&body) {
            session.refresh.clear();
            let _ = save(&session);
            return Err(ended());
        }
        return Err(refusal(status, &body));
    }
    let v: Value = serde_json::from_str(&body).map_err(|_| ProviderError::malformed(ID, "invalid JSON"))?;
    let new = keep(&v, &mut session).map_err(store)?;
    let token = new.0.clone();
    *held = Some(new);
    Ok(token)
}

/// Tells OpenAI that the sign-in is no longer used, and forgets it here in any case.
pub async fn sign_out() -> AppResult<()> {
    let mut held = ACCESS.lock().await;
    *held = None;
    let old = load()?;
    // The number of this PC stays the same for the next sign-in.
    save(&Session { host: old.host, ..Default::default() })?;
    if old.refresh.is_empty() {
        return Ok(());
    }
    let revoke = async {
        let v = send_json(ID, client().get(DISCOVERY).timeout(Duration::from_secs(8))).await.ok()?;
        let to = Url::parse(v["revocation_endpoint"].as_str()?).ok()?;
        let openai =
            to.scheme() == "https" && to.host_str().is_some_and(|h| h == "openai.com" || h.ends_with(".openai.com"));
        let fields =
            [("token", old.refresh.as_str()), ("token_type_hint", "refresh_token"), ("client_id", &old.client)];
        let req = client().post(to).timeout(Duration::from_secs(8)).header("Content-Type", FORM).body(form(&fields));
        (openai && req.send().await.ok()?.status().is_success()).then_some(())
    };
    if revoke.await.is_none() {
        tracing::warn!("chatgpt: signed out on this PC; OpenAI could not be told");
    }
    Ok(())
}

/// Messages for the codes OpenAI documents for plan usage.
fn refusal(status: u16, body: &str) -> ProviderError {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    let e = if v["error"].is_object() { &v["error"] } else { &v };
    let code = e["code"].as_str().unwrap_or_default();
    let (kind, message) = match code {
        "subscription_sharing_usage_limit_exceeded" => (
            ProviderErrorKind::Quota,
            "The limit of your ChatGPT plan is used up for now. See Manage usage under AI Providers, or choose another provider.",
        ),
        "subscription_sharing_user_not_eligible" => {
            (ProviderErrorKind::Forbidden, "OpenAI does not let this ChatGPT account use its plan in other apps.")
        }
        "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable" => {
            (ProviderErrorKind::Server, "ChatGPT plan usage is not available at the moment. Try again later.")
        }
        "subscription_sharing_invalid_user" => return ended(),
        _ => {
            let detail = Some(extract_message(body))
                .filter(|m| !m.is_empty())
                .or_else(|| v["detail"].as_str().map(|d| super::types::scrub(&d.chars().take(300).collect::<String>())))
                .unwrap_or_default();
            let kind = match status {
                401 => return ended(),
                400 | 422 => ProviderErrorKind::BadRequest,
                403 => ProviderErrorKind::Forbidden,
                404 => ProviderErrorKind::ModelUnavailable,
                413 => ProviderErrorKind::PayloadTooLarge,
                429 => ProviderErrorKind::RateLimited,
                _ => ProviderErrorKind::Server,
            };
            let start = match kind {
                ProviderErrorKind::Forbidden => "OpenAI refused the use of your ChatGPT plan; it may not be offered in your region",
                ProviderErrorKind::RateLimited => "Too many requests at the moment",
                ProviderErrorKind::ModelUnavailable => "This model is not available to your account",
                _ => "OpenAI could not answer the request",
            };
            let message = if detail.is_empty() { format!("{start} ({status}).") } else { format!("{start} ({status}). {detail}") };
            return ProviderError::new(ID, kind, message);
        }
    };
    err(kind, message)
}

pub async fn list_models() -> Result<Vec<ModelInfo>, ProviderError> {
    let token = access(None).await?;
    let req = client().get(format!("{OPENAI_BASE}/models")).bearer_auth(token).timeout(Duration::from_secs(20));
    let resp = req.send().await.map_err(|e| ProviderError::from_reqwest(ID, &e))?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| ProviderError::from_reqwest(ID, &e))?;
    if !status.is_success() {
        return Err(refusal(status.as_u16(), &body));
    }
    parse_models(&serde_json::from_str(&body).map_err(|_| ProviderError::malformed(ID, "invalid JSON"))?)
}

fn parse_models(v: &Value) -> Result<Vec<ModelInfo>, ProviderError> {
    let list =
        v["data"].as_array().or(v["models"].as_array()).ok_or_else(|| ProviderError::malformed(ID, "models list"))?;
    Ok(list
        .iter()
        .filter(|m| m["visibility"].as_str().map_or(true, |v| v == "list"))
        .filter_map(|m| m["id"].as_str().or(m["slug"].as_str()))
        .map(|id| ModelInfo { id: id.to_string(), uses: vec!["text"], free: false })
        .collect())
}

/// The model to start with: a small one, because correcting text is easy work and must be quick.
pub fn first_choice(models: &[ModelInfo]) -> Option<&str> {
    let small = models.iter().find(|m| m.id.contains("mini") || m.id.contains("nano"));
    small.or(models.first()).map(|m| m.id.as_str())
}

/// Text in, text out.
pub(super) async fn answer(model: &str, system: &str, user: &str, fast: bool) -> Result<String, ProviderError> {
    let token = access(None).await?;
    let base = OPENAI_BASE;
    match ask(base, &token, model, system, user, fast).await {
        Err(e) if e.kind == ProviderErrorKind::Auth => {
            ask(base, &access(Some(&token)).await?, model, system, user, fast).await
        }
        // Not every model takes a reasoning level.
        Err(e) if fast && e.kind == ProviderErrorKind::BadRequest => {
            ask(base, &token, model, system, user, false).await
        }
        r => r,
    }
}

async fn ask(
    base: &str,
    token: &str,
    model: &str,
    system: &str,
    user: &str,
    fast: bool,
) -> Result<String, ProviderError> {
    // These are the only fields this way of access needs; many others are refused.
    let mut body = json!({
        "model": model,
        "instructions": system,
        "input": [{ "role": "user", "content": user }],
        "store": false,
        "stream": true
    });
    if fast {
        body["reasoning"] = json!({ "effort": "low" });
    }
    let req =
        client().post(format!("{base}/responses")).bearer_auth(token).timeout(Duration::from_secs(180)).json(&body);
    let mut resp = req.send().await.map_err(|e| ProviderError::from_reqwest(ID, &e))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.map_err(|e| ProviderError::from_reqwest(ID, &e))?;
        return Err(refusal(status.as_u16(), &body));
    }
    let mut stream = Stream::default();
    while let Some(part) = resp.chunk().await.map_err(|e| ProviderError::from_reqwest(ID, &e))? {
        if let Some(done) = stream.push(&part) {
            return done;
        }
    }
    Err(ProviderError::malformed(ID, "the answer stopped early"))
}

/// Collects an answer that arrives in pieces. Only `response.completed` counts as success.
#[derive(Default)]
struct Stream {
    bytes: Vec<u8>,
    text: String,
}

impl Stream {
    fn push(&mut self, part: &[u8]) -> Option<Result<String, ProviderError>> {
        self.bytes.extend_from_slice(part);
        while let Some(end) = self.bytes.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.bytes.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(v) = line.strip_prefix("data:").and_then(|d| serde_json::from_str::<Value>(d.trim()).ok()) else {
                continue;
            };
            match v["type"].as_str().unwrap_or_default() {
                "response.output_text.delta" => self.text.push_str(v["delta"].as_str().unwrap_or_default()),
                "response.completed" => {
                    let whole = super::enhancement::parse_openai(&v["response"]).unwrap_or_default();
                    let text = if whole.is_empty() { self.text.trim().to_string() } else { whole };
                    return Some(Ok(text));
                }
                "response.failed" => {
                    return Some(Err(refusal(500, &json!({ "error": v["response"]["error"] }).to_string())))
                }
                "error" => return Some(Err(refusal(500, &v.to_string()))),
                "response.incomplete" => {
                    return Some(Err(ProviderError::malformed(ID, "the answer was cut off")));
                }
                _ => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt() -> Attempt {
        Attempt {
            state: "st&ate".into(),
            nonce: "n".into(),
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into(),
            redirect: "http://127.0.0.1:5000/auth/callback".into(),
        }
    }

    #[test]
    fn address_of_the_sign_in_page() {
        let mut s = Session { host: "urn:uuid:1".into(), ..Default::default() };
        let get = |s: &Session, k: &str| {
            let url = Url::parse(&authorize_url(&attempt(), s)).unwrap();
            assert_eq!(url.host_str(), Some("auth.openai.com"));
            let v = url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
            v
        };
        assert_eq!(get(&s, "client_id").as_deref(), Some("dynamic_agent_client"));
        assert_eq!(get(&s, "agent_name_hint").as_deref(), Some("Voiscription"));
        assert_eq!(get(&s, "state").as_deref(), Some("st&ate"));
        // The example of RFC 7636, appendix B.
        assert_eq!(get(&s, "code_challenge").as_deref(), Some("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        s.client = "oaiapp_1".into();
        assert_eq!(get(&s, "client_id").as_deref(), Some("oaiapp_1"));
        assert_eq!(get(&s, "agent_name_hint"), None);
    }

    #[test]
    fn only_the_right_answer_of_the_browser_counts() {
        let read = |l: &str| read_reply(l, "abc");
        assert_eq!(
            read("GET /auth/callback?code=c1&state=abc&client_id=oaiapp_9 HTTP/1.1"),
            Reply::Code { code: "c1".into(), client: Some("oaiapp_9".into()) }
        );
        assert_eq!(read("GET /auth/callback?code=c1&state=wrong HTTP/1.1"), Reply::Other);
        assert_eq!(read("GET /auth/callback?code=c1 HTTP/1.1"), Reply::Other);
        assert_eq!(read("GET /favicon.ico HTTP/1.1"), Reply::Other);
        assert_eq!(read("POST /auth/callback?code=c1&state=abc HTTP/1.1"), Reply::Other);
        assert_eq!(read("GET /auth/callback?error=access_denied&state=abc HTTP/1.1"), Reply::Refused);
    }

    #[tokio::test]
    async fn waits_through_other_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let door = Door { state: "abc".into(), start: "/start/x".into(), forward: format!("http://{at}/openai") };
        let wait = tokio::spawn(async move { wait_for_browser(listener, &door).await });
        // A connection that sends nothing must not hold up the others.
        let _idle = TcpStream::connect(at).await.unwrap();
        let get = |path: &str| client().get(format!("http://{at}{path}")).send();
        assert_eq!(get("/favicon.ico").await.unwrap().status(), 404);
        assert!(get("/start/x").await.unwrap().url().as_str().ends_with("/openai"), "forwarded");
        let page = get("/auth/callback?code=c&state=abc").await.unwrap();
        assert_eq!(page.status(), 200);
        assert!(page.text().await.unwrap().contains("close this tab"));
        assert_eq!(wait.await.unwrap(), Reply::Code { code: "c".into(), client: None });
    }

    #[test]
    fn identity_must_be_for_this_app_and_this_attempt() {
        let token =
            |claims: Value| json!({ "id_token": format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string())) });
        let good = json!({ "iss": "https://auth.openai.com", "aud": ["me"], "nonce": "n", "exp": 1000 });
        assert!(check_identity(&token(good.clone()), "me", "n", 900).is_ok());
        for (k, v) in
            [("iss", json!("https://evil.example")), ("aud", json!("you")), ("nonce", json!("old")), ("exp", json!(1))]
        {
            let mut bad = good.clone();
            bad[k] = v;
            assert!(check_identity(&token(bad), "me", "n", 900).is_err(), "{k}");
        }
        assert!(check_identity(&json!({}), "me", "n", 900).is_err());
    }

    #[test]
    fn answers_arrive_in_pieces() {
        let mut s = Stream::default();
        let all = "event: x\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"नम\"}\n\n\
                   data: {\"type\":\"response.output_text.delta\",\"delta\":\"स्ते\"}\n\n\
                   data: {\"type\":\"response.completed\",\"response\":{\"output\":[]}}\n\n";
        let mut got = None;
        for b in all.as_bytes().chunks(5) {
            got = got.or(s.push(b));
        }
        assert_eq!(got.unwrap().unwrap(), "नमस्ते");

        let failed = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"subscription_sharing_usage_limit_exceeded\",\"message\":\"x\"}}}\n";
        let e = Stream::default().push(failed.as_bytes()).unwrap().unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Quota);
    }

    #[test]
    fn refusals_are_explained() {
        assert_eq!(refusal(403, r#"{"detail":"Region not served"}"#).kind, ProviderErrorKind::Forbidden);
        assert!(refusal(403, r#"{"detail":"Region not served"}"#).message.contains("Region not served"));
        assert_eq!(refusal(401, "{}").kind, ProviderErrorKind::Auth);
        assert!(sign_in_is_over(r#"{"error":"invalid_grant"}"#));
        assert!(sign_in_is_over(r#"{"error":{"code":"refresh_token_reused"}}"#));
        assert!(!sign_in_is_over(r#"{"error":"temporarily_unavailable"}"#));
    }

    #[test]
    fn only_listed_models_are_offered() {
        let v = json!({ "data": [{ "id": "big", "visibility": "list" }, { "id": "secret", "visibility": "hide" }, { "id": "x-mini" }] });
        let m = parse_models(&v).unwrap();
        assert_eq!(m.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["big", "x-mini"]);
        assert_eq!(first_choice(&m), Some("x-mini"));
    }
}
