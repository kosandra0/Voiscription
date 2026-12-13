//! Optional accounts and cloud storage (Supabase). Everything goes through Rust; the pages never see a token.
//! The address and the publishable key below are public by design: each signed-in user reaches only their own rows
//! (row level security, see `supabase/migrations`). No server key exists in the app. Provider API keys, audio, file
//! paths and logs are never sent.

pub mod auth;
pub mod local;
pub mod service;
pub mod sync;
pub mod update;

use std::time::Duration;

use reqwest::{Method, RequestBuilder};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::transcription::http::client;

const URL: &str = "https://cysgsjcpfpikgytptscr.supabase.co";
const KEY: &str = "sb_publishable_xZHHd7Xc4cfcJLh5eTdKbg_3fASVBva";
const TIMEOUT: Duration = Duration::from_secs(60);

/// An answer that was not a success. `status` 0: the service was not reached.
#[derive(Debug)]
pub struct Refusal {
    pub status: u16,
    pub message: String,
}

impl From<Refusal> for AppError {
    fn from(r: Refusal) -> Self {
        AppError::Cloud(r.message)
    }
}

/// The account service. `base` differs from the official one only in tests.
#[derive(Clone, Debug)]
pub struct Api {
    pub base: String,
}

impl Api {
    pub fn official() -> Self {
        Api { base: URL.into() }
    }

    /// A request with the app's public key, and the user's token when there is one.
    pub fn request(&self, method: Method, path: &str, token: Option<&str>) -> RequestBuilder {
        let req = client().request(method, format!("{}{path}", self.base)).header("apikey", KEY).timeout(TIMEOUT);
        match token {
            Some(t) => req.bearer_auth(t),
            None => req,
        }
    }

    /// Sends a request. An empty answer is `Null`. Errors are sentences for the user; nothing of the request is kept.
    pub async fn send(&self, req: RequestBuilder) -> AppResult<Value> {
        Ok(self.try_send(req).await?)
    }

    /// As `send`, with the status, for the cases that depend on it.
    pub async fn try_send(&self, req: RequestBuilder) -> Result<Value, Refusal> {
        let response = req.send().await.map_err(|_| unreachable_service())?;
        let status = response.status();
        let body = response.text().await.map_err(|_| unreachable_service())?;
        let value: Value =
            if body.trim().is_empty() { Value::Null } else { serde_json::from_str(&body).unwrap_or(Value::Null) };
        if status.is_success() {
            Ok(value)
        } else {
            Err(Refusal { status: status.as_u16(), message: explain(status.as_u16(), &value) })
        }
    }
}

fn unreachable_service() -> Refusal {
    Refusal { status: 0, message: "Could not reach the account service. Check your internet connection.".into() }
}

/// The error codes of the account service in plain words.
fn explain(status: u16, body: &Value) -> String {
    let code = ["error_code", "code", "error"].iter().find_map(|k| body[*k].as_str()).unwrap_or("");
    let known = match code {
        "invalid_credentials" | "invalid_grant" => "The email or password is not right.",
        "email_not_confirmed" => "Confirm your email first: open the link in the mail, then sign in.",
        "user_already_exists" | "email_exists" => "There is already an account for this email. Sign in instead.",
        "over_email_send_rate_limit" => "Too many emails were sent just now. Try again later.",
        "over_request_rate_limit" => "Too many tries. Wait a minute and try again.",
        "email_address_not_authorized" => {
            "The account service cannot send email to this address yet. Sign in with Google, GitHub, Discord or \
             Spotify instead."
        }
        "email_address_invalid" => "That email address is not accepted.",
        "mfa_verification_failed" | "mfa_totp_verify_not_enabled" => {
            "That code is not right. Use the newest code in your authenticator app."
        }
        "provider_disabled" => "This way of signing in is switched off at the moment.",
        "same_password" => "Choose a password you have not used for this account.",
        "42501" | "insufficient_aal" => "The account service refused this. Sign out, sign in again and retry.",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let said = ["msg", "message", "error_description"].iter().find_map(|k| body[*k].as_str()).unwrap_or("");
    if said.is_empty() {
        format!("The account service answered with an error ({status}).")
    } else {
        format!("The account service said: {}", said.chars().take(200).collect::<String>())
    }
}

#[cfg(test)]
pub(crate) mod fake {
    //! A small stand-in for the account service: answers by method and path, and keeps what was asked.

    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::Api;

    #[derive(Clone, Debug)]
    pub struct Asked {
        pub method: String,
        pub path: String,
        pub head: String,
        pub body: String,
    }

    /// `answer` gets each request and returns the status and the body.
    pub fn serve(answer: impl Fn(&Asked) -> (u16, String) + Send + 'static) -> (Api, Arc<Mutex<Vec<Asked>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api { base: format!("http://{}", listener.local_addr().unwrap()) };
        let log = Arc::new(Mutex::new(Vec::new()));
        let kept = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut req = Vec::new();
                let mut buf = [0u8; 8192];
                let (head_end, length) = loop {
                    let Ok(n) = s.read(&mut buf) else { break (0, 0) };
                    if n == 0 {
                        break (0, 0);
                    }
                    req.extend_from_slice(&buf[..n]);
                    let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4) else { continue };
                    let head = String::from_utf8_lossy(&req[..end]).to_lowercase();
                    let len = head.split("content-length: ").nth(1).and_then(|l| l.lines().next()?.parse().ok());
                    break (end, len.unwrap_or(0usize));
                };
                if head_end == 0 {
                    continue;
                }
                while req.len() < head_end + length {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&req[..head_end]).to_string();
                let mut words = head.split(' ');
                let asked = Asked {
                    method: words.next().unwrap_or("").to_string(),
                    path: words.next().unwrap_or("").to_string(),
                    body: String::from_utf8_lossy(&req[head_end..]).to_string(),
                    head: head.to_lowercase(),
                };
                let (status, body) = answer(&asked);
                kept.lock().unwrap().push(asked);
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes());
            }
        });
        (api, log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn service_errors_are_put_in_plain_words() {
        let wrong = explain(400, &json!({"error_code":"invalid_credentials","msg":"Invalid login credentials"}));
        assert_eq!(wrong, "The email or password is not right.");
        assert!(explain(429, &json!({"error_code":"over_email_send_rate_limit"})).contains("Too many emails"));
        assert_eq!(explain(400, &json!({"message":"boom"})), "The account service said: boom");
        assert_eq!(explain(503, &Value::Null), "The account service answered with an error (503).");
    }

    #[tokio::test]
    async fn requests_carry_the_public_key_and_the_token() {
        let (api, log) = fake::serve(|_| (200, String::new()));
        let v = api.send(api.request(Method::GET, "/rest/v1/x", Some("tok"))).await.unwrap();
        assert!(v.is_null());
        let asked = log.lock().unwrap()[0].clone();
        assert!(asked.head.contains("apikey: sb_publishable_"));
        assert!(asked.head.contains("authorization: bearer tok"));
    }
}
