//! Signing in: email and password, Google, GitHub, Discord and Spotify, and the authenticator-app second step.
//!
//! Browser sign-ins come back to a small server on this PC (`http://127.0.0.1:<port>`) with a one-time code that is
//! useless without the secret kept in this process (PKCE). The session is kept in Windows Credential Manager.

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Notify};

use super::Api;
use crate::error::{AppError, AppResult};
use crate::security;

pub const PROVIDERS: &[&str] = &["google", "github", "discord", "spotify"];
const CALLBACK: &str = "/auth-callback";
pub const BROWSER_TIME: Duration = Duration::from_secs(5 * 60);
/// The page that the link in a confirmation or password mail opens. It is on the website, not on this PC, so the link
/// works on any device (a phone, another PC) and when the app is closed. The address must be on the account service's
/// list of allowed addresses.
pub const MAIL_PAGE: &str = "https://kosandra0.github.io/Voiscription/account.html";
static CANCEL: Notify = Notify::const_new();

fn refused(message: impl Into<String>) -> AppError {
    AppError::Cloud(message.into())
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds.
    pub expires_at: i64,
    pub user_id: String,
}

impl Session {
    pub(super) fn from_reply(v: &Value) -> AppResult<Session> {
        let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
        let (Some(access_token), Some(refresh_token)) = (text("access_token"), text("refresh_token")) else {
            return Err(refused("The account service did not return a sign-in."));
        };
        let lifetime = v["expires_in"].as_i64().unwrap_or(3600);
        let user_id = v["user"]["id"]
            .as_str()
            .map(str::to_string)
            .or_else(|| claim(&access_token, "sub"))
            .ok_or_else(|| refused("The account service did not name the account."))?;
        Ok(Session { access_token, refresh_token, expires_at: chrono::Utc::now().timestamp() + lifetime, user_id })
    }

    /// Whether this sign-in has passed the second step.
    pub fn passed_two_step(&self) -> bool {
        claim(&self.access_token, "aal").as_deref() == Some("aal2")
    }
}

/// A claim of the token. Only for what to show and ask; the server checks the token itself.
fn claim(token: &str, name: &str) -> Option<String> {
    let middle = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(middle.trim_end_matches('=')).ok()?;
    serde_json::from_slice::<Value>(&bytes).ok()?[name].as_str().map(str::to_string)
}

// ---------- where the session is kept ----------

pub fn load(store: &str) -> AppResult<Option<Session>> {
    Ok(security::read_long(store)?.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn save(store: &str, session: &Session) -> AppResult<()> {
    let text = serde_json::to_string(session).map_err(|e| AppError::Internal(e.to_string()))?;
    security::store_long(store, &text)
}

pub fn forget(store: &str) -> AppResult<()> {
    security::store_long(store, "")
}

// ---------- the account ----------

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub id: String,
    pub provider: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: String,
    pub email: String,
    pub identities: Vec<Identity>,
    /// The authenticator app, once it has been set up and checked.
    pub totp: Option<String>,
    /// Set-ups that were started and never finished.
    pub unfinished: Vec<String>,
}

fn user_from(v: &Value) -> AppResult<User> {
    let id = v["id"].as_str().ok_or_else(|| refused("The account service did not name the account."))?;
    let text = |x: &Value| x.as_str().unwrap_or("").to_string();
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let identities = list("identities")
        .iter()
        .map(|i| Identity {
            id: text(&i["identity_id"]),
            provider: text(&i["provider"]),
            email: text(&i["identity_data"]["email"]),
        })
        .collect();
    let factors = list("factors");
    let verified = |f: &&Value| f["status"] == "verified";
    Ok(User {
        id: id.to_string(),
        email: text(&v["email"]),
        identities,
        totp: factors.iter().find(|f| f["factor_type"] == "totp" && verified(f)).map(|f| text(&f["id"])),
        unfinished: factors.iter().filter(|f| !verified(f)).map(|f| text(&f["id"])).collect(),
    })
}

pub async fn user(api: &Api, token: &str) -> AppResult<User> {
    user_from(&api.send(api.request(Method::GET, "/auth/v1/user", Some(token))).await?)
}

async fn token(api: &Api, grant: &str, body: Value) -> AppResult<Session> {
    let path = format!("/auth/v1/token?grant_type={grant}");
    Session::from_reply(&api.send(api.request(Method::POST, &path, None).json(&body)).await?)
}

pub fn check_email(email: &str) -> AppResult<String> {
    let email = email.trim();
    let plain = !email.chars().any(|c| c.is_whitespace() || c.is_control());
    match email.split_once('@') {
        Some((name, host)) if plain && !name.is_empty() && host.contains('.') && email.len() <= 254 => Ok(email.into()),
        _ => Err(AppError::Validation("Enter a valid email address.".into())),
    }
}

pub fn check_password(password: &str) -> AppResult<()> {
    if (8..=72).contains(&password.len()) {
        Ok(())
    } else {
        Err(AppError::Validation("A password needs 8 to 72 characters.".into()))
    }
}

pub async fn with_password(api: &Api, email: &str, password: &str) -> AppResult<Session> {
    let email = check_email(email)?;
    token(api, "password", json!({ "email": email, "password": password })).await
}

pub async fn exchange(api: &Api, code: &str, verifier: &str) -> AppResult<Session> {
    token(api, "pkce", json!({ "auth_code": code, "code_verifier": verifier })).await
}

pub async fn refresh(api: &Api, session: &Session) -> AppResult<Session> {
    token(api, "refresh_token", json!({ "refresh_token": session.refresh_token })).await
}

/// The part of an address that tells the account service where the link of a mail leads.
fn mail_query() -> String {
    url::form_urlencoded::Serializer::new(String::new()).append_pair("redirect_to", MAIL_PAGE).finish()
}

/// Makes an account. `None`: a confirmation mail was sent; its link confirms the address on the website, and the
/// person then signs in with the email and password.
pub async fn sign_up(api: &Api, email: &str, password: &str) -> AppResult<Option<Session>> {
    let email = check_email(email)?;
    check_password(password)?;
    let path = format!("/auth/v1/signup?{}", mail_query());
    let body = json!({ "email": email, "password": password });
    let v = api.send(api.request(Method::POST, &path, None).json(&body)).await?;
    Ok(match v["access_token"].as_str() {
        Some(_) => Some(Session::from_reply(&v)?),
        None => None,
    })
}

/// Sends the mail for a forgotten password. Its link opens the website page where the new password is chosen.
pub async fn recover(api: &Api, email: &str) -> AppResult<()> {
    let email = check_email(email)?;
    let path = format!("/auth/v1/recover?{}", mail_query());
    api.send(api.request(Method::POST, &path, None).json(&json!({ "email": email }))).await.map(|_| ())
}

pub async fn set_password(api: &Api, access: &str, password: &str) -> AppResult<()> {
    check_password(password)?;
    let req = api.request(Method::PUT, "/auth/v1/user", Some(access)).json(&json!({ "password": password }));
    api.send(req).await.map(|_| ())
}

/// Ends this sign-in on the server. Other PCs stay signed in.
pub async fn sign_out(api: &Api, access: &str) -> AppResult<()> {
    api.send(api.request(Method::POST, "/auth/v1/logout?scope=local", Some(access))).await.map(|_| ())
}

// ---------- the authenticator app ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Enrolment {
    pub factor_id: String,
    /// A picture of the code to scan, as a `data:` address.
    pub qr: String,
    /// The same key in letters, for typing it in by hand.
    pub secret: String,
}

pub async fn enrol(api: &Api, access: &str) -> AppResult<Enrolment> {
    // A set-up that was abandoned blocks the next one.
    for id in user(api, access).await?.unfinished {
        unenrol(api, access, &id).await?;
    }
    let body = json!({ "factor_type": "totp", "friendly_name": "Authenticator app", "issuer": "Voiscription" });
    let v = api.send(api.request(Method::POST, "/auth/v1/factors", Some(access)).json(&body)).await?;
    let qr = v["totp"]["qr_code"].as_str().unwrap_or("");
    let secret = v["totp"]["secret"].as_str().unwrap_or("");
    let factor_id = v["id"].as_str().unwrap_or("");
    if factor_id.is_empty() || qr.is_empty() || secret.is_empty() {
        return Err(refused("The account service did not return a code to scan."));
    }
    Ok(Enrolment { factor_id: factor_id.into(), qr: picture(qr), secret: secret.into() })
}

/// The service sends the picture as SVG text or already as a `data:` address.
fn picture(qr: &str) -> String {
    let svg = qr.strip_prefix("data:image/svg+xml;utf-8,").unwrap_or(qr);
    format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg))
}

fn factor_path(factor: &str) -> AppResult<String> {
    if factor.is_empty() || !factor.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(AppError::Validation("Unknown two-step set-up.".into()));
    }
    Ok(format!("/auth/v1/factors/{factor}"))
}

/// Checks a 6-digit code and returns the sign-in that has passed the second step.
pub async fn verify_code(api: &Api, access: &str, factor: &str, code: &str) -> AppResult<Session> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::Validation("Enter the 6 digits from your authenticator app.".into()));
    }
    let path = factor_path(factor)?;
    let challenge =
        api.send(api.request(Method::POST, &format!("{path}/challenge"), Some(access)).json(&json!({}))).await?;
    let body = json!({ "challenge_id": challenge["id"], "code": code });
    let v = api.send(api.request(Method::POST, &format!("{path}/verify"), Some(access)).json(&body)).await?;
    Session::from_reply(&v)
}

pub async fn unenrol(api: &Api, access: &str, factor: &str) -> AppResult<()> {
    api.send(api.request(Method::DELETE, &factor_path(factor)?, Some(access))).await.map(|_| ())
}

// ---------- the browser ----------

/// A value that cannot be guessed, made of characters an address may hold.
fn random() -> String {
    let seed = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4(), uuid::Uuid::new_v4()];
    let mut hash = Sha256::new();
    for part in seed {
        hash.update(part.as_bytes());
    }
    URL_SAFE_NO_PAD.encode(hash.finalize())
}

/// The sign-in page of `provider`, which comes back to `redirect` with a code that only `verifier` can use.
fn authorize(api: &Api, provider: &str, redirect: &str, verifier: &str) -> AppResult<String> {
    if !PROVIDERS.contains(&provider) {
        return Err(AppError::Validation("Unknown way of signing in.".into()));
    }
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url =
        Url::parse(&format!("{}/auth/v1/authorize", api.base)).map_err(|e| AppError::Internal(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("provider", provider)
        .append_pair("redirect_to", redirect)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "s256");
    Ok(url.into())
}

/// The way back from the browser: a server on this PC for one sign-in.
pub struct Loopback {
    listener: TcpListener,
    port: u16,
    path: String,
    /// A path nobody can guess, which forwards to the sign-in page. Explorer, which opens the browser when the app
    /// runs as administrator, cuts addresses after about 260 characters.
    start: String,
    verifier: String,
}

impl Loopback {
    pub async fn new() -> AppResult<Loopback> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        Ok(Loopback {
            listener,
            port,
            path: format!("{CALLBACK}/{}", random()),
            start: format!("/start/{}", random()),
            verifier: random(),
        })
    }

    fn redirect(&self) -> String {
        format!("http://127.0.0.1:{}{}", self.port, self.path)
    }

    /// Where the browser starts for this provider.
    fn authorize_url(&self, api: &Api, provider: &str) -> AppResult<String> {
        authorize(api, provider, &self.redirect(), &self.verifier)
    }

    /// Waits for the browser and turns its code into a sign-in. `forward` is where the start page sends it.
    pub async fn finish(self, api: &Api, forward: String, wait: Duration) -> AppResult<Session> {
        let door = Door { path: self.path.clone(), start: self.start.clone(), forward };
        let code = tokio::select! {
            reply = wait_for_browser(self.listener, &door) => match reply {
                Reply::Code(code) => code,
                Reply::Refused(why) => return Err(refused(why)),
                Reply::Other => return Err(refused("The sign-in was not completed.")),
            },
            _ = CANCEL.notified() => return Err(AppError::Cancelled),
            _ = tokio::time::sleep(wait) => {
                return Err(refused("No answer from the browser in time. Try again."))
            }
        };
        exchange(api, &code, &self.verifier).await
    }
}

/// Stops waiting for the browser.
pub fn cancel() {
    #[cfg(target_os = "android")]
    app_link::forget();
    CANCEL.notify_waiters();
}

/// The whole sign-in with Google, GitHub, Discord or Spotify. `open` shows an address in the user's browser.
/// `keep` (Android): the sign-in may be finished after Android has ended and restarted the app.
pub async fn with_provider(
    api: &Api,
    provider: &str,
    keep: bool,
    open: impl FnOnce(&str) -> AppResult<()>,
) -> AppResult<Session> {
    // A second click starts again.
    cancel();
    #[cfg(target_os = "android")]
    return app_link::sign_in(api, provider, keep, open).await.map_err(|e| add_hint(provider, e));
    #[cfg(not(target_os = "android"))]
    {
        let _ = keep;
        through_this_pc(api, provider, open).await
    }
}

#[cfg(not(target_os = "android"))]
async fn through_this_pc(api: &Api, provider: &str, open: impl FnOnce(&str) -> AppResult<()>) -> AppResult<Session> {
    let back = Loopback::new().await?;
    let forward = back.authorize_url(api, provider)?;
    open(&format!("http://127.0.0.1:{}{}", back.port, back.start))?;
    back.finish(api, forward, BROWSER_TIME).await.map_err(|e| add_hint(provider, e))
}

/// Says what to do when the sign-in service could not get an email address from the provider.
fn add_hint(provider: &str, e: AppError) -> AppError {
    let AppError::Cloud(message) = &e else { return e };
    if !message.contains("Error getting user email from external provider") {
        return e;
    }
    let hint = match provider {
        "spotify" => {
            "Spotify did not share your email address. While the Spotify app is in development mode, your Spotify \
             account must be added under User Management in the Spotify developer dashboard, and the account needs an \
             email address."
        }
        _ => "The service did not share an email address. Check that the account has a verified email address.",
    };
    AppError::Cloud(format!("{}. {hint}", message.trim_end_matches('.')))
}

/// Android: the browser comes back through a page of the website that opens a link of the app. Android 11 and newer
/// freeze an app that is behind the browser, so a server inside the app (as on a PC) would never answer.
#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub mod app_link {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use super::*;

    /// Must be on the account service's list of allowed addresses (every page of the website is).
    const RETURN_PAGE: &str = "https://kosandra0.github.io/Voiscription/app.html";
    const SCHEME: &str = "com.voiscrption.app";
    const STORE: &str = "browser-sign-in";
    const TIME: Duration = Duration::from_secs(10 * 60);

    static LINK: Mutex<Option<String>> = Mutex::new(None);
    static ARRIVED: Notify = Notify::const_new();
    static WAITING: AtomicUsize = AtomicUsize::new(0);

    /// A sign-in that is open in the browser.
    #[derive(Serialize, Deserialize)]
    struct Open {
        state: String,
        verifier: String,
        until: i64,
    }

    struct Waits;
    impl Waits {
        fn new() -> Waits {
            WAITING.fetch_add(1, Ordering::SeqCst);
            Waits
        }
    }
    impl Drop for Waits {
        fn drop(&mut self) {
            WAITING.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn take() -> Option<String> {
        LINK.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// The app was opened by a link. True: nobody is waiting for it, so `finish` must be called.
    pub fn arrived(link: String) -> bool {
        *LINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(link);
        ARRIVED.notify_one();
        WAITING.load(Ordering::SeqCst) == 0
    }

    pub fn unread() -> bool {
        LINK.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    pub fn forget() {
        let _ = security::store_long(STORE, "");
    }

    async fn next() -> String {
        loop {
            if let Some(link) = take() {
                return link;
            }
            ARRIVED.notified().await;
        }
    }

    /// Only the answer to the sign-in with this `state` counts: any app or page can open the link.
    pub(super) fn read(link: &str, state: &str) -> Reply {
        let Ok(url) = Url::parse(link) else { return Reply::Other };
        let same = url.query_pairs().any(|(k, v)| k == "s" && v == state);
        if url.scheme() != SCHEME || url.host_str() != Some("auth") || state.is_empty() || !same {
            return Reply::Other;
        }
        answer(&url)
    }

    pub async fn sign_in(
        api: &Api,
        provider: &str,
        keep: bool,
        open: impl FnOnce(&str) -> AppResult<()>,
    ) -> AppResult<Session> {
        let now = Open { state: random(), verifier: random(), until: chrono::Utc::now().timestamp() + 600 };
        let start = authorize(api, provider, &format!("{RETURN_PAGE}?s={}", now.state), &now.verifier)?;
        if keep {
            security::store_long(STORE, &serde_json::to_string(&now).unwrap_or_default())?;
        }
        let _waits = Waits::new();
        open(&start)?;
        let answered = async {
            loop {
                match read(&next().await, &now.state) {
                    Reply::Code(code) => return Ok(code),
                    Reply::Refused(why) => return Err(refused(why)),
                    Reply::Other => {}
                }
            }
        };
        let code = tokio::select! {
            code = answered => code,
            _ = CANCEL.notified() => return Err(AppError::Cancelled),
            _ = tokio::time::sleep(TIME) => Err(refused("No answer from the browser in time. Try again.")),
        };
        forget();
        exchange(api, &code?, &now.verifier).await
    }

    /// Finishes a sign-in whose app was ended by Android while the browser was open.
    pub async fn finish(api: &Api) -> AppResult<Option<Session>> {
        let Some(link) = take() else { return Ok(None) };
        let saved = security::read_long(STORE)?.unwrap_or_default();
        let Ok(open) = serde_json::from_str::<Open>(&saved) else { return Ok(None) };
        if open.until < chrono::Utc::now().timestamp() {
            forget();
            return Ok(None);
        }
        match read(&link, &open.state) {
            Reply::Other => Ok(None),
            Reply::Refused(why) => {
                forget();
                Err(refused(why))
            }
            Reply::Code(code) => {
                forget();
                exchange(api, &code, &open.verifier).await.map(Some)
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Reply {
    /// Not the answer we wait for: another page, an icon, or a wrong path.
    Other,
    Refused(String),
    Code(String),
}

/// Reads the first line of the browser's request.
fn read_reply(line: &str, path: &str) -> Reply {
    let mut words = line.split(' ');
    let (Some("GET"), Some(asked)) = (words.next(), words.next()) else { return Reply::Other };
    let Ok(url) = Url::parse("http://127.0.0.1").and_then(|u| u.join(asked)) else { return Reply::Other };
    if url.path() != path {
        return Reply::Other;
    }
    answer(&url)
}

/// The code or the refusal in the address the browser came back with.
fn answer(url: &Url) -> Reply {
    let get = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    if get("error").is_some() || get("error_code").is_some() {
        let why = get("error_description").unwrap_or_default();
        return Reply::Refused(if why.is_empty() {
            "The sign-in was refused or cancelled.".into()
        } else {
            format!("The sign-in was refused: {}", why.chars().take(200).collect::<String>())
        });
    }
    match get("code") {
        Some(code) if !code.is_empty() => Reply::Code(code),
        _ => Reply::Other,
    }
}

struct Door {
    path: String,
    start: String,
    forward: String,
}

async fn serve(mut stream: TcpStream, path: String, start: String, forward: String, found: mpsc::Sender<Reply>) {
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
    if !forward.is_empty() && line.split(' ').nth(1) == Some(start.as_str()) {
        let answer = format!(
            "HTTP/1.1 302 Found\r\nLocation: {forward}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
             Content-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.shutdown().await;
        return;
    }
    let reply = read_reply(line, &path);
    let (status, title, message) = match &reply {
        Reply::Other => ("404 Not Found", "Nothing here", ""),
        Reply::Refused(_) => ("200 OK", "Not signed in", "You can close this tab and return to Voiscription."),
        Reply::Code(_) => ("200 OK", "Almost done", "You can close this tab. Voiscription finishes the sign-in."),
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Voiscription</title><style>body{{font:16px system-ui;display:grid;\
         place-content:center;height:90vh;text-align:center;color-scheme:light dark}}</style><h1>{title}</h1><p>{message}</p>"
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

async fn wait_for_browser(listener: TcpListener, door: &Door) -> Reply {
    let (tx, mut rx) = mpsc::channel(1);
    loop {
        tokio::select! {
            Some(reply) = rx.recv() => return reply,
            // Browsers also open connections they do not use, so each one has its own task.
            Ok((stream, _)) = listener.accept() => {
                tokio::spawn(serve(stream, door.path.clone(), door.start.clone(), door.forward.clone(), tx.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake;
    use super::*;

    fn token_with(claims: Value) -> String {
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string()))
    }

    fn reply(aal: &str) -> String {
        let access = token_with(json!({ "sub": "u1", "aal": aal }));
        json!({ "access_token": access, "refresh_token": "r1", "expires_in": 3600, "user": { "id": "u1" } }).to_string()
    }

    #[test]
    fn only_the_expected_address_is_answered() {
        let path = "/auth-callback/abc";
        assert_eq!(read_reply("GET /auth-callback/abc?code=c1 HTTP/1.1", path), Reply::Code("c1".into()));
        assert_eq!(read_reply("GET /auth-callback/zzz?code=c1 HTTP/1.1", path), Reply::Other);
        assert_eq!(read_reply("POST /auth-callback/abc?code=c1 HTTP/1.1", path), Reply::Other);
        assert_eq!(read_reply("GET /favicon.ico HTTP/1.1", path), Reply::Other);
        assert_eq!(read_reply("GET /auth-callback/abc HTTP/1.1", path), Reply::Other);
        let no = read_reply("GET /auth-callback/abc?error=access_denied&error_description=No+thanks HTTP/1.1", path);
        assert_eq!(no, Reply::Refused("The sign-in was refused: No thanks".into()));
    }

    #[test]
    fn a_link_into_the_app_must_belong_to_this_sign_in() {
        use app_link::read;
        assert_eq!(read("com.voiscrption.app://auth?s=abc&code=c1", "abc"), Reply::Code("c1".into()));
        for other in [
            "com.voiscrption.app://auth?s=zzz&code=c1",
            "com.voiscrption.app://auth?code=c1",
            "com.voiscrption.app://else?s=abc&code=c1",
            "https://auth?s=abc&code=c1",
            "com.voiscrption.app://auth?s=abc",
            "nonsense",
        ] {
            assert_eq!(read(other, "abc"), Reply::Other, "{other}");
        }
        assert_eq!(read("com.voiscrption.app://auth?s=&code=c1", ""), Reply::Other);
        let no = read("com.voiscrption.app://auth?s=abc&error=access_denied&error_description=No+thanks", "abc");
        assert_eq!(no, Reply::Refused("The sign-in was refused: No thanks".into()));
    }

    #[test]
    fn emails_and_passwords_are_checked_before_sending() {
        assert_eq!(check_email("  a@b.co ").unwrap(), "a@b.co");
        for bad in ["", "a", "a@b", "@b.co", "a b@c.de"] {
            assert!(check_email(bad).is_err(), "{bad}");
        }
        assert!(check_password("1234567").is_err());
        assert!(check_password("12345678").is_ok());
    }

    #[tokio::test]
    async fn a_browser_sign_in_comes_back_through_this_pc() {
        let (api, log) = fake::serve(|a| match a.path.as_str() {
            "/auth/v1/token?grant_type=pkce" => (200, reply("aal1")),
            _ => (404, "{}".into()),
        });
        let session = with_provider(&api, "github", false, |start| {
            let start = start.to_string();
            tokio::spawn(async move {
                // What the browser does: the start page, then back with a code.
                let no_follow = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
                let page = no_follow.get(&start).send().await.unwrap();
                let forward = Url::parse(page.headers()["location"].to_str().unwrap()).unwrap();
                let q = |k: &str| forward.query_pairs().find(|(n, _)| n == k).unwrap().1.into_owned();
                assert_eq!(q("provider"), "github");
                assert_eq!(q("code_challenge_method"), "s256");
                let back = format!("{}?code=the-code", q("redirect_to"));
                assert!(back.starts_with("http://127.0.0.1:"));
                reqwest::get(back).await.unwrap();
            });
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(session.user_id, "u1");
        assert!(!session.passed_two_step());
        let sent = log.lock().unwrap()[0].body.clone();
        assert!(sent.contains("\"auth_code\":\"the-code\"") && sent.contains("code_verifier"));
    }

    #[tokio::test]
    async fn mail_links_lead_to_the_website_and_not_to_this_pc() {
        let (api, log) = fake::serve(|a| {
            if a.path.starts_with("/auth/v1/signup") {
                (200, r#"{"id":"u1"}"#.into())
            } else {
                (200, "{}".into())
            }
        });
        assert!(sign_up(&api, "a@b.co", "12345678").await.unwrap().is_none(), "no session before the mail is opened");
        recover(&api, "a@b.co").await.unwrap();
        let asked = log.lock().unwrap();
        let want = "redirect_to=https%3A%2F%2Fkosandra0.github.io%2FVoiscription%2Faccount.html";
        assert_eq!(asked[0].path, format!("/auth/v1/signup?{want}"));
        assert_eq!(asked[1].path, format!("/auth/v1/recover?{want}"));
        for a in asked.iter() {
            assert!(!a.path.contains("127.0.0.1") && !a.body.contains("code_challenge"), "{}", a.path);
        }
    }

    #[tokio::test]
    async fn the_second_step_challenges_then_verifies() {
        let (api, log) = fake::serve(|a| {
            if a.path.ends_with("/challenge") {
                (200, r#"{"id":"c9"}"#.into())
            } else {
                (200, reply("aal2"))
            }
        });
        assert!(verify_code(&api, "t", "ab-12", "12345").await.is_err());
        assert!(verify_code(&api, "t", "../x", "123456").await.is_err());
        let s = verify_code(&api, "t", "ab-12", "123 456").await.unwrap();
        assert!(s.passed_two_step());
        let asked = log.lock().unwrap();
        assert_eq!(asked[0].path, "/auth/v1/factors/ab-12/challenge");
        assert_eq!(asked[1].path, "/auth/v1/factors/ab-12/verify");
        assert!(asked[1].body.contains("\"code\":\"123456\"") && asked[1].body.contains("c9"));
    }

    #[test]
    fn the_account_lists_its_sign_ins_and_two_step() {
        let u = user_from(&json!({
            "id": "u1", "email": "a@b.co",
            "identities": [{ "identity_id": "i1", "provider": "google", "identity_data": { "email": "a@b.co" } }],
            "factors": [
                { "id": "f1", "factor_type": "totp", "status": "verified" },
                { "id": "f2", "factor_type": "totp", "status": "unverified" }
            ]
        }))
        .unwrap();
        assert_eq!(u.identities[0].id, "i1");
        assert_eq!((u.totp.as_deref(), u.unfinished.as_slice()), (Some("f1"), &["f2".to_string()][..]));
        assert!(picture("<svg/>").starts_with("data:image/svg+xml;base64,"));
        assert_eq!(picture("data:image/svg+xml;utf-8,<svg/>"), picture("<svg/>"));
    }

    #[test]
    fn the_session_is_kept_in_its_own_credential_entry() {
        let store = format!("test-{}", uuid::Uuid::new_v4().simple());
        assert_eq!(load(&store).unwrap(), None);
        let s =
            Session { access_token: "a".repeat(3000), refresh_token: "r".into(), expires_at: 1, user_id: "u".into() };
        save(&store, &s).unwrap();
        assert_eq!(load(&store).unwrap(), Some(s));
        forget(&store).unwrap();
        assert_eq!(load(&store).unwrap(), None);
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;
    use crate::cloud::fake;

    fn said(e: AppError) -> String {
        e.to_string()
    }

    #[test]
    fn a_missing_email_address_is_explained() {
        let refused_by = || refused("The sign-in was refused: Error getting user email from external provider");
        let spotify = said(add_hint("spotify", refused_by()));
        assert!(spotify.starts_with("The sign-in was refused: Error getting user email from external provider. "));
        assert!(spotify.contains("User Management"));
        let github = said(add_hint("github", refused_by()));
        assert!(github.contains("verified email address") && !github.contains("Spotify"));
    }

    #[tokio::test]
    async fn a_password_is_saved_for_the_signed_in_account() {
        let (api, log) = fake::serve(|_| (200, "{}".into()));
        // Too short: nothing is sent.
        assert!(set_password(&api, "tok", "short").await.is_err());
        assert!(log.lock().unwrap().is_empty());
        set_password(&api, "tok", "a long enough one").await.unwrap();
        let asked = log.lock().unwrap();
        assert_eq!((asked[0].method.as_str(), asked[0].path.as_str()), ("PUT", "/auth/v1/user"));
        assert!(asked[0].head.to_lowercase().contains("bearer tok"));
        assert_eq!(asked[0].body, r#"{"password":"a long enough one"}"#);
    }

    #[tokio::test]
    async fn a_refused_password_says_why() {
        let (api, _) = fake::serve(|_| (422, r#"{"error_code":"same_password","msg":"x"}"#.into()));
        let e = set_password(&api, "tok", "a long enough one").await.unwrap_err();
        assert!(e.to_string().contains("password you have not used"));
    }

    #[test]
    fn other_errors_stay_as_they_are() {
        assert_eq!(
            said(add_hint("spotify", refused("The sign-in was refused: access_denied"))),
            "The sign-in was refused: access_denied"
        );
        assert!(matches!(add_hint("spotify", AppError::Cancelled), AppError::Cancelled));
    }
}
