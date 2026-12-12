//! Qwen Cloud (Alibaba Model Studio) speech adapter. Shapes follow docs.qwencloud.com (read 2026-12-12).
//! * Live: task protocol over `/api-ws/v1/inference`: `run-task` -> `task-started` -> binary PCM16 frames ->
//!   `result-generated` (one sentence, revised until `sentence_end`) -> `finish-task` -> `task-finished`.
//! * File: `qwen3-asr-flash` through the OpenAI-compatible endpoint with an inline data URI (10 MB / 5 min limit).
//!   The long-file `*-filetrans` models need a public URL, so this app cannot use them without hosting the file.
//! * Text: OpenAI-compatible chat (see `compat.rs`).
//!
//! Keys belong to one region; a key from another region is refused with 401.

use base64::Engine;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use super::http::{client, send_json};
use super::protocol::{build_request, LiveEvent, LiveProtocol};
use super::types::{scrub, FileTranscription, ProviderError, ProviderErrorKind, TranscriptionOptions};

const P: &str = "qwen";
pub const LIVE_RATE: u32 = 16_000;
/// 3 min of 16 kHz PCM16 is 5.8 MB, 7.7 MB as base64: below the documented 10 MB limit.
pub const FILE_CHUNK_SECS: u32 = 180;

/// (settings value, endpoint region ID).
pub const REGIONS: &[(&str, &str)] =
    &[("intl", "ap-southeast-1"), ("cn", "cn-beijing"), ("eu", "eu-central-1"), ("us", "us-east-1")];

/// Languages documented for `language_hints`.
const HINTS: &[&str] = &[
    "zh", "en", "ja", "ko", "vi", "th", "id", "ms", "tl", "hi", "ar", "fr", "de", "es", "pt", "ru", "it", "nl", "sv",
    "da", "fi", "no", "el", "pl", "cs", "hu", "ro", "bg", "hr", "sk",
];

fn host(region: &str) -> String {
    let id = REGIONS.iter().find(|(k, _)| *k == region).map(|(_, v)| *v).unwrap_or("ap-southeast-1");
    format!("{id}.maas.qwencloudapi.com")
}

pub fn compat_base(region: &str) -> String {
    format!("https://{}/compatible-mode/v1", host(region))
}

pub struct QwenLive {
    key: String,
    model: String,
    region: String,
    language: Option<String>,
    vocabulary: Vec<String>,
    task_id: String,
    connection: u32,
}

impl QwenLive {
    pub fn new(key: String, model: String, opts: &TranscriptionOptions, region: &str) -> Self {
        let language = opts
            .language
            .as_deref()
            .and_then(|l| l.split(['-', '_']).next())
            .map(str::to_lowercase)
            .filter(|l| HINTS.contains(&l.as_str()));
        QwenLive {
            key,
            model,
            region: region.into(),
            language,
            vocabulary: opts.vocabulary.clone(),
            task_id: String::new(),
            connection: 0,
        }
    }
}

impl LiveProtocol for QwenLive {
    fn provider(&self) -> &'static str {
        P
    }
    fn model(&self) -> &str {
        &self.model
    }
    fn sample_rate(&self) -> u32 {
        LIVE_RATE
    }
    fn frame_ms(&self) -> u32 {
        100
    }
    fn client_commits(&self) -> bool {
        false
    }
    fn request(&self) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, ProviderError> {
        let url = format!("wss://{}/api-ws/v1/inference", host(&self.region));
        build_request(P, &url, &[("Authorization", format!("Bearer {}", self.key))])
    }
    fn setup_messages(&mut self) -> Vec<String> {
        self.task_id = uuid::Uuid::new_v4().to_string();
        self.connection += 1;
        // Heartbeats keep the task open while the speaker is silent.
        let mut params = json!({ "format": "pcm", "sample_rate": LIVE_RATE, "heartbeat": true });
        if let Some(l) = &self.language {
            params["language_hints"] = json!([l]);
        }
        if !self.vocabulary.is_empty() {
            params["vocabulary"] =
                self.vocabulary.iter().map(|w| (w.clone(), json!(4))).collect::<serde_json::Map<_, _>>().into();
        }
        let msg = json!({
            "header": { "action": "run-task", "task_id": self.task_id, "streaming": "duplex" },
            "payload": {
                "task_group": "audio", "task": "asr", "function": "recognition",
                "model": self.model, "parameters": params, "input": {}
            }
        });
        vec![msg.to_string()]
    }
    fn audio_message(&self, pcm16: &[u8]) -> Message {
        Message::Binary(pcm16.to_vec().into())
    }
    fn commit_message(&self) -> Option<String> {
        None
    }
    fn end_messages(&self, _pending_speech: bool) -> Vec<String> {
        vec![json!({
            "header": { "action": "finish-task", "task_id": self.task_id, "streaming": "duplex" },
            "payload": { "input": {} }
        })
        .to_string()]
    }
    fn finishes_explicitly(&self) -> bool {
        true
    }
    fn parse(&mut self, text: &str) -> Vec<LiveEvent> {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return vec![] };
        let header = &v["header"];
        match header["event"].as_str().unwrap_or("") {
            "task-started" => vec![LiveEvent::Ready],
            "task-finished" => vec![LiveEvent::Finished],
            "task-failed" => {
                let code = header["error_code"].as_str().unwrap_or("");
                let msg = header["error_message"].as_str().unwrap_or("the task failed");
                let lower = format!("{code} {msg}").to_lowercase();
                let kind = if lower.contains("apikey") || lower.contains("api-key") || lower.contains("api key") {
                    ProviderErrorKind::Auth
                } else if lower.contains("quota") || lower.contains("arrearage") {
                    ProviderErrorKind::Quota
                } else if lower.contains("throttling") || lower.contains("rate limit") {
                    ProviderErrorKind::RateLimited
                } else if lower.contains("model") {
                    ProviderErrorKind::ModelUnavailable
                } else if lower.contains("access") || lower.contains("denied") {
                    ProviderErrorKind::Forbidden
                } else {
                    ProviderErrorKind::BadRequest
                };
                let msg = scrub(&msg.chars().take(300).collect::<String>());
                let msg = if code.is_empty() { msg } else { format!("{msg} ({})", scrub(code)) };
                vec![LiveEvent::Error(ProviderError::new(P, kind, msg))]
            }
            "result-generated" => {
                let s = &v["payload"]["output"]["sentence"];
                let id = s["sentence_id"].as_i64().unwrap_or(0);
                if s["heartbeat"].as_bool().unwrap_or(false) || id == 0 {
                    return vec![];
                }
                let text = s["text"].as_str().unwrap_or("").to_string();
                // Sentence ids start again on every connection.
                let item_id = if self.connection > 1 { format!("q{}.{id}", self.connection) } else { format!("q{id}") };
                if s["sentence_end"].as_bool().unwrap_or(false) {
                    vec![LiveEvent::Final { item_id, text }]
                } else if text.is_empty() {
                    vec![]
                } else {
                    vec![LiveEvent::Partial { item_id, text }]
                }
            }
            _ => vec![],
        }
    }
}

/// Checks the key and region by opening the authenticated socket and closing it: no task, no audio, no usage.
/// Qwen documents no model-list endpoint, so the curated models are not confirmed by this.
pub async fn check_key(key: &str, region: &str) -> Result<(), ProviderError> {
    let p = QwenLive::new(key.into(), String::new(), &Default::default(), region);
    let fut = tokio_tungstenite::connect_async(p.request()?);
    match tokio::time::timeout(std::time::Duration::from_secs(15), fut).await {
        Err(_) => {
            Err(ProviderError::new(P, ProviderErrorKind::Timeout, "Qwen Cloud did not answer within 15 seconds."))
        }
        Ok(Err(e)) => {
            let mut e = super::session::map_ws_error(P, e);
            if matches!(e.kind, ProviderErrorKind::Auth | ProviderErrorKind::Forbidden) {
                e.message = format!("{} Keys work only in the region they were created in.", e.message);
            }
            Err(e)
        }
        Ok(Ok((mut ws, _))) => {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), ws.close(None)).await;
            Ok(())
        }
    }
}

fn file_body(model: &str, wav: &[u8], opts: &TranscriptionOptions) -> Value {
    let data = format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(wav));
    let mut asr = json!({ "enable_itn": false });
    if let Some(l) = opts.language.as_deref().and_then(|l| l.split(['-', '_']).next()).filter(|l| !l.is_empty()) {
        asr["language"] = json!(l.to_lowercase());
    }
    json!({
        "model": model,
        "messages": [{ "role": "user", "content": [{ "type": "input_audio", "input_audio": { "data": data } }] }],
        "stream": false,
        "asr_options": asr
    })
}

pub async fn transcribe_file(
    key: &str,
    model: &str,
    wav: Vec<u8>,
    opts: &TranscriptionOptions,
    region: &str,
) -> Result<FileTranscription, ProviderError> {
    let body = file_body(model, &wav, opts);
    drop(wav);
    let req = client()
        .post(format!("{}/chat/completions", compat_base(region)))
        .bearer_auth(key)
        .timeout(std::time::Duration::from_secs(600))
        .json(&body);
    parse_file(&send_json(P, req).await?)
}

fn parse_file(v: &Value) -> Result<FileTranscription, ProviderError> {
    let m = &v["choices"][0]["message"];
    let text = m["content"].as_str().ok_or_else(|| ProviderError::malformed(P, "missing text"))?;
    // `annotations` is documented as one object; accept a list as well.
    let language = m["annotations"]["language"].as_str().or_else(|| m["annotations"][0]["language"].as_str());
    // This endpoint returns no timestamps, so none are stored.
    Ok(FileTranscription {
        text: text.trim().into(),
        segments: vec![],
        language: language.map(String::from),
        turns: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(lang: &str) -> QwenLive {
        let opts = TranscriptionOptions::new(lang, vec!["Voiscrption".into()]);
        QwenLive::new("k".repeat(20), "qwen-audio-3.1-asr-flash-streaming".into(), &opts, "eu")
    }

    #[test]
    fn run_task_shape_and_region() {
        let mut p = live("hi-IN");
        let req = p.request().unwrap();
        assert_eq!(req.uri().to_string(), "wss://eu-central-1.maas.qwencloudapi.com/api-ws/v1/inference");
        let run: Value = serde_json::from_str(&p.setup_messages()[0]).unwrap();
        assert_eq!(run["header"]["action"], "run-task");
        assert_eq!(run["header"]["streaming"], "duplex");
        assert_eq!(run["payload"]["parameters"]["sample_rate"], 16000);
        assert_eq!(run["payload"]["parameters"]["language_hints"][0], "hi");
        assert_eq!(run["payload"]["parameters"]["vocabulary"]["Voiscrption"], 4);
        let end: Value = serde_json::from_str(&p.end_messages(true)[0]).unwrap();
        assert_eq!(end["header"]["task_id"], run["header"]["task_id"]);
        // A language the service does not document as a hint is left to automatic detection.
        let run: Value = serde_json::from_str(&live("bn").setup_messages()[0]).unwrap();
        assert!(run["payload"]["parameters"].get("language_hints").is_none());
        assert!(host("nonsense").starts_with("ap-southeast-1."));
    }

    #[test]
    fn sentences_are_revised_then_finalized() {
        let mut p = live("en");
        let msg = |s: &str| {
            format!(r#"{{"header":{{"event":"result-generated"}},"payload":{{"output":{{"sentence":{s}}}}}}}"#)
        };
        assert!(p.parse(&msg(r#"{"sentence_id":0,"heartbeat":true,"text":""}"#)).is_empty());
        assert!(p.parse(&msg(r#"{"sentence_id":1,"sentence_begin":true,"text":"","sentence_end":false}"#)).is_empty());
        assert_eq!(
            p.parse(&msg(r#"{"sentence_id":1,"text":"hel","sentence_end":false,"stash":{"text":"x"}}"#)),
            vec![LiveEvent::Partial { item_id: "q1".into(), text: "hel".into() }]
        );
        assert_eq!(
            p.parse(&msg(r#"{"sentence_id":1,"text":"Hello.","sentence_end":true}"#)),
            vec![LiveEvent::Final { item_id: "q1".into(), text: "Hello.".into() }]
        );
        let e = p.parse(r#"{"header":{"event":"task-failed","error_code":"InvalidApiKey","error_message":"Invalid API-key provided."}}"#);
        assert!(matches!(&e[0], LiveEvent::Error(e) if e.kind == ProviderErrorKind::Auth));
    }

    #[test]
    fn file_request_and_response() {
        let b = file_body("qwen3-asr-flash", &[1, 2, 3], &TranscriptionOptions::new("en-IN", vec![]));
        assert_eq!(b["messages"][0]["content"][0]["input_audio"]["data"], "data:audio/wav;base64,AQID");
        assert_eq!(b["asr_options"]["language"], "en");
        let v =
            json!({"choices":[{"message":{"content":" Hi. ","annotations":[{"type":"audio_info","language":"en"}]}}]});
        let r = parse_file(&v).unwrap();
        assert_eq!((r.text.as_str(), r.language.as_deref()), ("Hi.", Some("en")));
        assert!(parse_file(&json!({"choices":[]})).is_err());
        // 3 minutes of audio as base64 stays below the 10 MB limit.
        assert!(u64::from(FILE_CHUNK_SECS + 5) * 32_000 * 4 / 3 < 10_000_000);
    }
}
