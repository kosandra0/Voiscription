//! OpenAI adapter.
//! * File: `POST /v1/audio/transcriptions` (multipart), default model `gpt-transcribe`.
//! * Live: Realtime transcription WebSocket `wss://api.openai.com/v1/realtime?intent=transcription`,
//!   `session.update` with `session.type = "transcription"`, PCM16 24 kHz, `turn_detection: null`
//!   (the documented live model does not accept server VAD, so the client commits utterances).
//!
//! Shapes follow the official transcription and realtime-transcription guides (read 2026-12-11).

use std::collections::HashMap;

use base64::Engine;
use serde_json::{json, Value};

use super::http::{client, send_json, ModelInfo, OPENAI_BASE};
use super::protocol::{build_request, LiveEvent, LiveProtocol};
use super::types::{FileTranscription, ProviderError, ProviderErrorKind, TimedSegment, TranscriptionOptions};

const P: &str = "openai";
pub const LIVE_RATE: u32 = 24_000;
/// Documented file upload limit is 25 MB; chunks are kept well below it.
pub const FILE_CHUNK_SECS: u32 = 600;

pub async fn list_models(key: &str) -> Result<Vec<ModelInfo>, ProviderError> {
    let v = send_json(
        P,
        client().get(format!("{OPENAI_BASE}/models")).bearer_auth(key).timeout(std::time::Duration::from_secs(20)),
    )
    .await?;
    let data = v.get("data").and_then(|d| d.as_array()).ok_or_else(|| ProviderError::malformed(P, "models list"))?;
    let mut out: Vec<ModelInfo> = data
        .iter()
        .filter_map(|m| m.get("id").and_then(|i| i.as_str()))
        .map(|id| ModelInfo { id: id.to_string(), uses: classify(id) })
        .filter(|m| !m.uses.is_empty())
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn classify(id: &str) -> Vec<&'static str> {
    let l = id.to_lowercase();
    if l.contains("live-transcribe") || l == "gpt-realtime-whisper" {
        vec!["live"]
    } else if l.contains("transcribe") || l.contains("whisper") {
        vec!["file"]
    } else if (l.starts_with("gpt-") || l.starts_with('o'))
        && !["audio", "realtime", "tts", "image", "embedding", "search", "moderation", "codex"]
            .iter()
            .any(|x| l.contains(x))
    {
        vec!["text"]
    } else {
        vec![]
    }
}

pub async fn transcribe_file(
    key: &str,
    model: &str,
    wav: Vec<u8>,
    opts: &TranscriptionOptions,
) -> Result<FileTranscription, ProviderError> {
    let verbose = model == "whisper-1";
    let part = reqwest::multipart::Part::bytes(wav)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|_| ProviderError::new(P, ProviderErrorKind::BadRequest, "invalid upload"))?;
    let mut form = reqwest::multipart::Form::new().part("file", part).text("model", model.to_string());
    if verbose {
        form = form.text("response_format", "verbose_json").text("timestamp_granularities[]", "segment");
    } else {
        form = form.text("response_format", "json");
    }
    if let Some(lang) = opts.language.as_ref().filter(|l| !l.is_empty()) {
        let code: String = lang.split(['-', '_']).next().unwrap_or(lang).to_lowercase();
        if model == "gpt-transcribe" {
            form = form.text("languages[]", code);
        } else {
            form = form.text("language", code);
        }
    }
    if !opts.vocabulary.is_empty() {
        if model == "gpt-transcribe" {
            for w in &opts.vocabulary {
                form = form.text("keywords[]", w.clone());
            }
        } else if !model.contains("diarize") {
            form = form.text("prompt", format!("Vocabulary: {}", opts.vocabulary.join(", ")));
        }
    }
    let req = client()
        .post(format!("{OPENAI_BASE}/audio/transcriptions"))
        .bearer_auth(key)
        .timeout(std::time::Duration::from_secs(600))
        .multipart(form);
    let v = send_json(P, req).await?;
    parse_file_response(&v)
}

fn parse_file_response(v: &Value) -> Result<FileTranscription, ProviderError> {
    let text = v.get("text").and_then(|t| t.as_str()).ok_or_else(|| ProviderError::malformed(P, "missing text"))?;
    let language = v
        .get("languages")
        .and_then(|l| l.as_array())
        .and_then(|a| a.first())
        .and_then(|l| l.get("code"))
        .and_then(|c| c.as_str())
        .or_else(|| v.get("language").and_then(|l| l.as_str()))
        .map(String::from);
    let segments = v
        .get("segments")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let start = s.get("start")?.as_f64()?;
                    let end = s.get("end")?.as_f64()?;
                    let text = s.get("text")?.as_str()?.trim().to_string();
                    Some(TimedSegment {
                        text,
                        start_ms: (start * 1000.0).round() as i64,
                        end_ms: (end * 1000.0).round() as i64,
                        speaker: s.get("speaker").and_then(|x| x.as_str()).map(String::from),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(FileTranscription { text: text.trim().to_string(), segments, language })
}

pub struct OpenAiLive {
    key: String,
    model: String,
    language: Option<String>,
    vocabulary: Vec<String>,
    delay: String,
    partials: HashMap<String, String>,
    finals_sent: std::collections::HashSet<String>,
}

impl OpenAiLive {
    pub fn new(key: String, model: String, opts: &TranscriptionOptions, delay: String) -> Self {
        OpenAiLive {
            key,
            model,
            language: opts.language.clone().filter(|l| !l.is_empty()),
            vocabulary: opts.vocabulary.clone(),
            delay,
            partials: HashMap::new(),
            finals_sent: Default::default(),
        }
    }
}

impl LiveProtocol for OpenAiLive {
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
        true
    }
    fn request(&self) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, ProviderError> {
        build_request(
            P,
            "wss://api.openai.com/v1/realtime?intent=transcription",
            &[("Authorization", format!("Bearer {}", self.key))],
        )
    }
    fn setup_messages(&self) -> Vec<String> {
        let mut transcription = json!({ "model": self.model });
        if self.model == "gpt-live-transcribe" {
            transcription["delay"] = json!(self.delay);
            if let Some(l) = &self.language {
                let code: String = l.split(['-', '_']).next().unwrap_or(l).to_lowercase();
                transcription["languages"] = json!([code]);
            }
            if !self.vocabulary.is_empty() {
                transcription["keywords"] = json!(self.vocabulary);
            }
        } else if let Some(l) = &self.language {
            transcription["language"] = json!(l.split(['-', '_']).next().unwrap_or(l).to_lowercase());
        }
        let msg = json!({
            "type": "session.update",
            "session": {
                "type": "transcription",
                "audio": {
                    "input": {
                        "format": { "type": "audio/pcm", "rate": LIVE_RATE },
                        "transcription": transcription,
                        "turn_detection": null
                    }
                }
            }
        });
        vec![msg.to_string()]
    }
    fn audio_message(&self, pcm16: &[u8]) -> String {
        json!({ "type": "input_audio_buffer.append", "audio": base64::engine::general_purpose::STANDARD.encode(pcm16) })
            .to_string()
    }
    fn commit_message(&self) -> Option<String> {
        Some(json!({ "type": "input_audio_buffer.commit" }).to_string())
    }
    fn end_messages(&self, pending_speech: bool) -> Vec<String> {
        if pending_speech {
            vec![json!({ "type": "input_audio_buffer.commit" }).to_string()]
        } else {
            vec![]
        }
    }
    fn parse(&mut self, text: &str) -> Vec<LiveEvent> {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return vec![];
        };
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let item = || v.get("item_id").and_then(|i| i.as_str()).unwrap_or("").to_string();
        match ty {
            "session.updated" => vec![LiveEvent::Ready],
            "input_audio_buffer.committed" => vec![LiveEvent::Committed { item_id: item() }],
            "conversation.item.input_audio_transcription.delta" => {
                let id = item();
                if self.finals_sent.contains(&id) {
                    // A delta that arrives after its item is final is stale: ignore it.
                    return vec![];
                }
                let delta = v.get("delta").and_then(|d| d.as_str()).unwrap_or("");
                let entry = self.partials.entry(id.clone()).or_default();
                entry.push_str(delta);
                vec![LiveEvent::Partial { item_id: id, text: entry.clone() }]
            }
            "conversation.item.input_audio_transcription.completed" => {
                let id = item();
                self.partials.remove(&id);
                if !self.finals_sent.insert(id.clone()) {
                    return vec![];
                }
                let t = v.get("transcript").and_then(|d| d.as_str()).unwrap_or("").to_string();
                vec![LiveEvent::Final { item_id: id, text: t }]
            }
            "conversation.item.input_audio_transcription.failed" => {
                let id = item();
                self.partials.remove(&id);
                let msg = v
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .map(super::types::scrub)
                    .unwrap_or_else(|| "one utterance could not be transcribed".into());
                let mut ev = vec![LiveEvent::Warning(format!("OpenAI: {msg}"))];
                if self.finals_sent.insert(id.clone()) {
                    ev.push(LiveEvent::Final { item_id: id, text: String::new() });
                }
                ev
            }
            "error" => {
                let err = v.get("error");
                let code = err.and_then(|e| e.get("code")).and_then(|c| c.as_str()).unwrap_or("");
                let msg = err.and_then(|e| e.get("message")).and_then(|m| m.as_str()).unwrap_or("unknown error");
                // Committing an empty/too-short buffer is harmless; ignore it.
                if code.contains("commit_empty") || msg.contains("buffer too small") {
                    return vec![];
                }
                let lower = format!("{code} {msg}").to_lowercase();
                let kind = if lower.contains("api key") || lower.contains("invalid_api_key") || lower.contains("auth") {
                    ProviderErrorKind::Auth
                } else if lower.contains("quota") || lower.contains("billing") {
                    ProviderErrorKind::Quota
                } else if lower.contains("rate") {
                    ProviderErrorKind::RateLimited
                } else if lower.contains("model") {
                    ProviderErrorKind::ModelUnavailable
                } else {
                    ProviderErrorKind::BadRequest
                };
                vec![LiveEvent::Error(ProviderError::new(P, kind, super::types::scrub(msg)))]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_json_and_verbose() {
        let v: Value =
            serde_json::from_str(r#"{"text":" Hello there. ","languages":[{"code":"en"}],"usage":{}}"#).unwrap();
        let r = parse_file_response(&v).unwrap();
        assert_eq!(r.text, "Hello there.");
        assert_eq!(r.language.as_deref(), Some("en"));
        assert!(r.segments.is_empty());
        let v: Value = serde_json::from_str(
            r#"{"text":"a b","language":"english","segments":[{"id":0,"start":0.0,"end":1.25,"text":" a"},{"id":1,"start":1.25,"end":2.5,"text":" b"}]}"#,
        )
        .unwrap();
        let r = parse_file_response(&v).unwrap();
        assert_eq!(r.segments.len(), 2);
        assert_eq!(r.segments[1].start_ms, 1250);
        assert_eq!(r.segments[1].end_ms, 2500);
    }

    #[test]
    fn live_session_update_shape() {
        let opts = TranscriptionOptions { language: Some("en-US".into()), vocabulary: vec!["Voiscrption".into()] };
        let p = OpenAiLive::new("sk-test-not-real".into(), "gpt-live-transcribe".into(), &opts, "low".into());
        let msg: Value = serde_json::from_str(&p.setup_messages()[0]).unwrap();
        assert_eq!(msg["type"], "session.update");
        assert_eq!(msg["session"]["type"], "transcription");
        let input = &msg["session"]["audio"]["input"];
        assert_eq!(input["format"]["rate"], 24000);
        assert_eq!(input["format"]["type"], "audio/pcm");
        assert!(input["turn_detection"].is_null());
        assert_eq!(input["transcription"]["languages"][0], "en");
        assert_eq!(input["transcription"]["keywords"][0], "Voiscrption");
        assert!(input["transcription"].get("language").is_none());
        let req = p.request().unwrap();
        assert_eq!(req.uri().to_string(), "wss://api.openai.com/v1/realtime?intent=transcription");
    }

    #[test]
    fn live_parse_deltas_and_finals_once() {
        let mut p = OpenAiLive::new("k".repeat(20), "gpt-live-transcribe".into(), &Default::default(), "low".into());
        assert_eq!(p.parse(r#"{"type":"session.updated"}"#), vec![LiveEvent::Ready]);
        p.parse(r#"{"type":"conversation.item.input_audio_transcription.delta","item_id":"i1","content_index":0,"delta":"Hel"}"#);
        let ev = p.parse(r#"{"type":"conversation.item.input_audio_transcription.delta","item_id":"i1","content_index":0,"delta":"lo"}"#);
        assert_eq!(ev, vec![LiveEvent::Partial { item_id: "i1".into(), text: "Hello".into() }]);
        let done = r#"{"type":"conversation.item.input_audio_transcription.completed","item_id":"i1","content_index":0,"transcript":"Hello."}"#;
        assert_eq!(p.parse(done), vec![LiveEvent::Final { item_id: "i1".into(), text: "Hello.".into() }]);
        assert!(p.parse(done).is_empty(), "final must be emitted once");
        assert!(p
            .parse(
                r#"{"type":"error","error":{"code":"input_audio_buffer_commit_empty","message":"buffer too small"}}"#
            )
            .is_empty());
        let ev = p.parse(r#"{"type":"error","error":{"type":"invalid_request_error","code":"invalid_api_key","message":"Incorrect API key"}}"#);
        assert!(matches!(&ev[0], LiveEvent::Error(e) if e.kind == ProviderErrorKind::Auth));
    }

    #[test]
    fn live_parse_handles_odd_event_sequences() {
        let mut p = OpenAiLive::new("k".repeat(20), "gpt-live-transcribe".into(), &Default::default(), "low".into());
        let delta = |id: &str, d: &str| {
            format!(r#"{{"type":"conversation.item.input_audio_transcription.delta","item_id":"{id}","delta":"{d}"}}"#)
        };
        let done = |id: &str, t: &str| {
            format!(
                r#"{{"type":"conversation.item.input_audio_transcription.completed","item_id":"{id}","transcript":"{t}"}}"#
            )
        };
        // Malformed, empty and unknown messages produce nothing.
        assert!(p.parse("not json").is_empty());
        assert!(p.parse("").is_empty());
        assert!(p.parse(r#"{"type":"rate_limits.updated"}"#).is_empty());
        // Interleaved items keep separate partials.
        p.parse(&delta("a", "one "));
        assert_eq!(p.parse(&delta("b", "two")), vec![LiveEvent::Partial { item_id: "b".into(), text: "two".into() }]);
        assert_eq!(
            p.parse(&delta("a", "more")),
            vec![LiveEvent::Partial { item_id: "a".into(), text: "one more".into() }]
        );
        // b completes before a; a delta for b after its final is stale and ignored.
        assert_eq!(p.parse(&done("b", "Two.")), vec![LiveEvent::Final { item_id: "b".into(), text: "Two.".into() }]);
        assert!(p.parse(&delta("b", "x")).is_empty());
        assert_eq!(p.parse(&done("a", "One more.")).len(), 1);
        // A failed utterance warns once and closes the item with an empty final, so the session can finish.
        let failed = r#"{"type":"conversation.item.input_audio_transcription.failed","item_id":"c","error":{"message":"bad audio"}}"#;
        let ev = p.parse(failed);
        assert!(matches!(&ev[0], LiveEvent::Warning(w) if w.contains("bad audio")));
        assert_eq!(ev[1], LiveEvent::Final { item_id: "c".into(), text: String::new() });
        assert_eq!(p.parse(failed).len(), 1, "a repeated failure only warns");
        // Error kinds, with the key scrubbed from the message.
        let rate = p.parse(r#"{"type":"error","error":{"code":"rate_limit_exceeded","message":"Rate limit reached"}}"#);
        assert!(matches!(&rate[0], LiveEvent::Error(e) if e.kind == ProviderErrorKind::RateLimited));
        let quota = p.parse(
            r#"{"type":"error","error":{"code":"insufficient_quota","message":"quota exceeded for sk-abcdefghijklmnopqrstuvwxyz123456"}}"#,
        );
        assert!(
            matches!(&quota[0], LiveEvent::Error(e) if e.kind == ProviderErrorKind::Quota && !e.message.contains("sk-abc"))
        );
    }

    #[test]
    fn model_classification() {
        assert_eq!(classify("gpt-transcribe"), vec!["file"]);
        assert_eq!(classify("gpt-live-transcribe"), vec!["live"]);
        assert_eq!(classify("whisper-1"), vec!["file"]);
        assert_eq!(classify("gpt-5-mini"), vec!["text"]);
        assert!(classify("text-embedding-3-small").is_empty());
        assert!(classify("gpt-realtime").is_empty());
    }
}
