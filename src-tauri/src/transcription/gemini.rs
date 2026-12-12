//! Google Gemini adapter (Gemini Developer API with a standard API key).
//! * Live: Live API WebSocket `BidiGenerateContent`, dedicated model `gemini-transcribe-live-1`,
//!   setup with `inputAudioTranscription`, wait for `setupComplete`, then
//!   `realtimeInput.audio` (PCM16 mono 16 kHz, ~100 ms chunks). Interim text arrives in
//!   `serverContent.interimInputTranscription`, finalized text in `serverContent.inputTranscription`.
//!   The server sends its JSON in binary WebSocket frames; `session::decode` reads both kinds.
//!   Connections last up to ~10 minutes; `goAway` + `sessionResumption` handles are used to resume.
//! * File: `models/{model}:generateContent` with inline audio. The model must be one the user's
//!   key can access (picked from the provider-returned list); no model is silently substituted.
//!   `gemini-transcribe-1` is documented for Google Cloud project/region credentials, which this
//!   release does not support (see docs/KNOWN_LIMITATIONS.md).

use base64::Engine;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use super::http::{client, send_json, ModelInfo, GEMINI_BASE};
use super::protocol::{build_request, LiveEvent, LiveProtocol};
use super::speakers::{self, Known};
use super::types::{FileTranscription, ProviderError, ProviderErrorKind, TranscriptionOptions};

const P: &str = "gemini";
pub const LIVE_RATE: u32 = 16_000;
/// Inline requests are limited to 20 MB total; 5 min of 16 kHz PCM16 is ~9.6 MB (~12.8 MB base64).
pub const FILE_CHUNK_SECS: u32 = 300;

/// Agent and media models that list `generateContent` but cannot transcribe or edit a text.
pub fn unsuitable(model: &str) -> bool {
    const OTHER: &[&str] = &[
        "embedding",
        "imagen",
        "tts",
        "image",
        "aqa",
        "veo",
        "antigravity",
        "deep-research",
        "computer-use",
        "robotics",
        "lyria",
        "banana",
    ];
    let model = model.to_lowercase();
    OTHER.iter().any(|x| model.contains(x))
}

pub async fn list_models(key: &str) -> Result<Vec<ModelInfo>, ProviderError> {
    let req = client()
        .get(format!("{GEMINI_BASE}/models?pageSize=1000"))
        .header("x-goog-api-key", key)
        .timeout(std::time::Duration::from_secs(20));
    let v = send_json(P, req).await?;
    let models =
        v.get("models").and_then(|m| m.as_array()).ok_or_else(|| ProviderError::malformed(P, "models list"))?;
    let mut out: Vec<ModelInfo> = models
        .iter()
        .filter_map(|m| {
            let id = m.get("name")?.as_str()?.trim_start_matches("models/").to_string();
            let methods: Vec<&str> = m
                .get("supportedGenerationMethods")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str()).collect())
                .unwrap_or_default();
            let mut uses = Vec::new();
            let l = id.to_lowercase();
            if methods.contains(&"bidiGenerateContent") && l.contains("transcribe") {
                uses.push("live");
            }
            if methods.contains(&"generateContent") && !unsuitable(&l) {
                uses.push("file");
                if !l.contains("transcribe") {
                    uses.push("text");
                }
            }
            Some(ModelInfo { id, uses, free: false })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// What to write and how, for a part of a recording. With `known` the voices are told apart.
fn file_instruction(opts: &TranscriptionOptions, known: Option<&Known>) -> String {
    let mut s = String::from(
        "Transcribe the speech in this audio verbatim, with natural punctuation and correct spelling. Do not add \
         commentary, headings or translations.",
    );
    s.push_str(match known {
        None => " Output only the transcript text with paragraph breaks, without timestamps or speaker names.",
        Some(_) => "",
    });
    s.push_str(
        " Keep the speaker's own words in every language: no synonyms, no more formal words, with the exact vowel signs and \
         endings of words in Indian and other languages, and with the English words people mix into them. Expect \
         accents, fast or unclear speech and phone or room sound: where a word is unclear, write the word that sounds like \
         it and makes sense in the sentence and the conversation. Let the feeling show through punctuation: a question \
         mark, an exclamation mark, an ellipsis. A pause for thought does not end a sentence. If there is no speech, \
         output nothing.",
    );
    s.push_str(if opts.latin {
        " Write every language in English (Latin) letters, the way people type it in a chat, for example \"main abhi so \
         raha hun\" for Hindi. Do not translate."
    } else {
        " Write each language in its own script, for example Hindi in Devanagari and English in Latin letters."
    });
    if let Some(l) = &opts.language {
        s.push_str(&format!(" The expected language is {l}."));
    } else if !opts.languages.is_empty() {
        s.push_str(&format!(
            " The speakers switch between these languages: {}. Write each part in the language that is spoken.",
            opts.languages.join(", ")
        ));
    }
    if !opts.vocabulary.is_empty() {
        s.push_str(&format!(" Spell these terms exactly when they occur: {}.", opts.vocabulary.join(", ")));
    }
    if let Some(known) = known {
        s.push_str(&known.instructions());
    }
    s
}

/// The request for one part. Samples of known voices come before the part itself.
fn file_body(wav: &[u8], opts: &TranscriptionOptions, known: Option<&Known>) -> Value {
    let sound = |wav: &[u8]| {
        let data = base64::engine::general_purpose::STANDARD.encode(wav);
        json!({ "inlineData": { "mimeType": "audio/wav", "data": data } })
    };
    let mut parts = vec![json!({ "text": file_instruction(opts, known) })];
    for v in known.iter().flat_map(|k| k.samples()) {
        parts.push(json!({ "text": format!("Sample of the voice of {}:", v.name) }));
        parts.push(sound(&crate::audio::wav::wav_bytes(&v.sample, LIVE_RATE)));
    }
    if parts.len() > 1 {
        parts.push(json!({ "text": "The audio to transcribe:" }));
    }
    parts.push(sound(wav));
    json!({ "contents": [{ "role": "user", "parts": parts }] })
}

/// `known`: tell the voices apart, with what is known from the parts before.
pub async fn transcribe_file(
    key: &str,
    model: &str,
    wav: Vec<u8>,
    opts: &TranscriptionOptions,
    known: Option<&Known>,
) -> Result<FileTranscription, ProviderError> {
    if model.is_empty() {
        return Err(ProviderError::new(
            P,
            ProviderErrorKind::ModelUnavailable,
            "Choose a Gemini file transcription model under AI Providers (test the key to load the list).",
        ));
    }
    let body = file_body(&wav, opts, known);
    drop(wav);
    let req = client()
        .post(format!("{GEMINI_BASE}/models/{model}:generateContent"))
        .header("x-goog-api-key", key)
        .timeout(std::time::Duration::from_secs(600))
        .json(&body);
    let v = send_json(P, req).await?;
    let text = extract_text(&v)?;
    let turns = if known.is_some() { speakers::parse(&text) } else { Vec::new() };
    let text = if known.is_some() { speakers::write(&turns) } else { text };
    Ok(FileTranscription { text, segments: Vec::new(), language: None, turns })
}

/// Reads `candidates[0].content.parts[].text`; maps safety blocks to a clear error.
pub fn extract_text(v: &Value) -> Result<String, ProviderError> {
    if let Some(reason) = v.get("promptFeedback").and_then(|p| p.get("blockReason")).and_then(|r| r.as_str()) {
        return Err(ProviderError::new(P, ProviderErrorKind::Refused, format!("The request was blocked ({reason}).")));
    }
    let cand = v
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| ProviderError::malformed(P, "no candidates"))?;
    let finish = cand.get("finishReason").and_then(|f| f.as_str()).unwrap_or("");
    let text: String = cand
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter(|p| !p.get("thought").and_then(|t| t.as_bool()).unwrap_or(false))
                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    if text.trim().is_empty() && matches!(finish, "SAFETY" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "RECITATION") {
        return Err(ProviderError::new(
            P,
            ProviderErrorKind::Refused,
            format!("The provider declined to respond ({finish})."),
        ));
    }
    if finish == "MAX_TOKENS" {
        tracing::warn!("gemini response hit MAX_TOKENS; transcript may be truncated");
    }
    Ok(text.trim().to_string())
}

pub struct GeminiLive {
    key: String,
    model: String,
    languages: Vec<String>,
    vocabulary: Vec<String>,
    resume_handle: Option<String>,
    turn: u64,
    interim: String,
}

impl GeminiLive {
    pub fn new(key: String, model: String, opts: &TranscriptionOptions) -> Self {
        GeminiLive {
            key,
            model,
            languages: opts.languages.clone(),
            vocabulary: opts.vocabulary.clone(),
            resume_handle: None,
            turn: 0,
            interim: String::new(),
        }
    }
    fn item_id(&self) -> String {
        format!("g{}", self.turn)
    }
}

impl LiveProtocol for GeminiLive {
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
        // The documented API-key flow passes the key as a query parameter. The URL is never logged.
        let url = format!(
            "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key={}",
            url::form_urlencoded::byte_serialize(self.key.as_bytes()).collect::<String>()
        );
        build_request(P, &url, &[])
    }
    fn setup_messages(&mut self) -> Vec<String> {
        let mut transcription = json!({ "mode": "VERBATIM" });
        // Empty: detect. Several: hints about the languages present, so that a switch is followed.
        transcription["languageCodes"] = json!(self.languages);
        if !self.vocabulary.is_empty() {
            transcription["customVocabulary"] = json!(self.vocabulary);
        }
        let mut resumption = json!({});
        if let Some(h) = &self.resume_handle {
            resumption["handle"] = json!(h);
        }
        let msg = json!({
            "setup": {
                "model": format!("models/{}", self.model),
                "generationConfig": { "responseModalities": ["TEXT"] },
                "inputAudioTranscription": transcription,
                "sessionResumption": resumption
            }
        });
        vec![msg.to_string()]
    }
    fn audio_message(&self, pcm16: &[u8]) -> Message {
        let msg = json!({
            "realtimeInput": {
                "audio": {
                    "data": base64::engine::general_purpose::STANDARD.encode(pcm16),
                    "mimeType": format!("audio/pcm;rate={LIVE_RATE}")
                }
            }
        });
        Message::Text(msg.to_string().into())
    }
    fn commit_message(&self) -> Option<String> {
        None
    }
    fn end_messages(&self, _pending_speech: bool) -> Vec<String> {
        vec![json!({ "realtimeInput": { "audioStreamEnd": true } }).to_string()]
    }
    fn can_reconnect(&self) -> bool {
        // With a resumption handle the session continues; without one a fresh transcription session works too,
        // because verbatim transcription needs no earlier context.
        true
    }
    fn forget_resume(&mut self) -> bool {
        self.resume_handle.take().is_some()
    }
    fn parse(&mut self, text: &str) -> Vec<LiveEvent> {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return vec![];
        };
        let mut ev = Vec::new();
        if v.get("setupComplete").is_some() {
            ev.push(LiveEvent::Ready);
        }
        if let Some(upd) = v.get("sessionResumptionUpdate") {
            let resumable = upd.get("resumable").and_then(|r| r.as_bool()).unwrap_or(false);
            if let (true, Some(h)) = (resumable, upd.get("newHandle").and_then(|h| h.as_str())) {
                self.resume_handle = Some(h.to_string());
            }
        }
        if v.get("goAway").is_some() {
            ev.push(LiveEvent::GoAway);
        }
        if let Some(sc) = v.get("serverContent") {
            if let Some(t) = sc.get("interimInputTranscription").and_then(|t| t.get("text")).and_then(|t| t.as_str()) {
                self.interim = t.to_string();
                ev.push(LiveEvent::Partial { item_id: self.item_id(), text: self.interim.clone() });
            }
            if let Some(t) = sc.get("inputTranscription").and_then(|t| t.get("text")).and_then(|t| t.as_str()) {
                let id = self.item_id();
                let code = sc["inputTranscription"]["languageCode"].as_str().unwrap_or("");
                if !code.is_empty() && !t.trim().is_empty() {
                    ev.push(LiveEvent::Language(code.to_string()));
                }
                ev.push(LiveEvent::Committed { item_id: id.clone() });
                ev.push(LiveEvent::Final { item_id: id, text: t.to_string() });
                self.turn += 1;
                self.interim.clear();
            }
        }
        if let Some(err) = v.get("error") {
            let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("unknown error");
            let status = err.get("status").and_then(|s| s.as_str()).unwrap_or("");
            let lower = format!("{status} {msg}").to_lowercase();
            let kind = if lower.contains("api key") || lower.contains("api_key") || lower.contains("unauthenticated") {
                ProviderErrorKind::Auth
            } else if lower.contains("permission_denied") || lower.contains("permission denied") {
                ProviderErrorKind::Forbidden
            } else if lower.contains("quota") {
                ProviderErrorKind::Quota
            } else if lower.contains("resource_exhausted") || lower.contains("rate limit") {
                ProviderErrorKind::RateLimited
            } else if lower.contains("not_found") || lower.contains("not found") {
                ProviderErrorKind::ModelUnavailable
            } else if lower.contains("unavailable") || lower.contains("high demand") || lower.contains("internal") {
                ProviderErrorKind::Server
            } else {
                ProviderErrorKind::BadRequest
            };
            ev.push(LiveEvent::Error(ProviderError::new(P, kind, super::types::scrub(msg))));
        }
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_and_audio_shapes() {
        let opts = TranscriptionOptions::new("en-US", vec!["Tauri".into()]);
        let mut p = GeminiLive::new("AIza-not-a-real-key-000".into(), "gemini-transcribe-live-1".into(), &opts);
        let setup: Value = serde_json::from_str(&p.setup_messages()[0]).unwrap();
        assert_eq!(setup["setup"]["model"], "models/gemini-transcribe-live-1");
        assert_eq!(setup["setup"]["generationConfig"]["responseModalities"][0], "TEXT");
        assert_eq!(setup["setup"]["inputAudioTranscription"]["languageCodes"][0], "en-US");
        assert_eq!(setup["setup"]["inputAudioTranscription"]["customVocabulary"][0], "Tauri");
        let audio: Value = serde_json::from_str(p.audio_message(&[0, 0, 1, 0]).to_text().unwrap()).unwrap();
        assert_eq!(audio["realtimeInput"]["audio"]["mimeType"], "audio/pcm;rate=16000");
        assert_eq!(audio["realtimeInput"]["audio"]["data"], "AAABAA==");
        let end: Value = serde_json::from_str(&p.end_messages(true)[0]).unwrap();
        assert_eq!(end["realtimeInput"]["audioStreamEnd"], true);
        assert!(p.request().unwrap().uri().to_string().starts_with("wss://generativelanguage.googleapis.com/ws/"));
    }

    #[test]
    fn parses_interim_final_and_resumption() {
        let mut p = GeminiLive::new("k".repeat(20), "gemini-transcribe-live-1".into(), &Default::default());
        assert_eq!(p.parse(r#"{"setupComplete":{}}"#), vec![LiveEvent::Ready]);
        assert_eq!(
            p.parse(r#"{"serverContent":{"interimInputTranscription":{"text":"hello wor"}}}"#),
            vec![LiveEvent::Partial { item_id: "g0".into(), text: "hello wor".into() }]
        );
        assert_eq!(
            p.parse(r#"{"serverContent":{"inputTranscription":{"text":"Hello world."}}}"#),
            vec![
                LiveEvent::Committed { item_id: "g0".into() },
                LiveEvent::Final { item_id: "g0".into(), text: "Hello world.".into() }
            ]
        );
        assert!(!p.resume_handle.is_some());
        p.parse(r#"{"sessionResumptionUpdate":{"newHandle":"h1","resumable":true}}"#);
        assert!(p.resume_handle.is_some());
        let setup: Value = serde_json::from_str(&p.setup_messages()[0]).unwrap();
        assert_eq!(setup["setup"]["sessionResumption"]["handle"], "h1");
        assert_eq!(p.parse(r#"{"goAway":{"timeLeft":"5s"}}"#), vec![LiveEvent::GoAway]);
    }

    #[test]
    fn live_parse_handles_odd_event_sequences() {
        let mut p = GeminiLive::new("k".repeat(20), "gemini-transcribe-live-1".into(), &Default::default());
        assert!(p.parse("{").is_empty());
        assert!(p.parse(r#"{"usageMetadata":{"totalTokenCount":3}}"#).is_empty());
        // A handle marked not resumable is not used.
        p.parse(r#"{"sessionResumptionUpdate":{"newHandle":"h0","resumable":false}}"#);
        assert!(!p.resume_handle.is_some());
        // Each finished turn gets a new item id, so two identical sentences are both kept.
        let fin = r#"{"serverContent":{"inputTranscription":{"text":"Yes."}}}"#;
        let a = p.parse(fin);
        let b = p.parse(fin);
        assert_eq!(a[0], LiveEvent::Committed { item_id: "g0".into() });
        assert_eq!(b[0], LiveEvent::Committed { item_id: "g1".into() });
        // The interim of the next turn uses the next id.
        assert_eq!(
            p.parse(r#"{"serverContent":{"interimInputTranscription":{"text":"and"}}}"#),
            vec![LiveEvent::Partial { item_id: "g2".into(), text: "and".into() }]
        );
        // goAway and a resumption handle in one message are both seen.
        let ev =
            p.parse(r#"{"goAway":{"timeLeft":"1s"},"sessionResumptionUpdate":{"newHandle":"h2","resumable":true}}"#);
        assert_eq!(ev, vec![LiveEvent::GoAway]);
        assert!(p.resume_handle.is_some());
        // Error text is scrubbed of anything that looks like a key.
        let ev = p.parse(r#"{"error":{"message":"bad key AIzaSyA-not-a-real-key-1234567890"}}"#);
        assert!(matches!(&ev[0], LiveEvent::Error(e) if !e.message.contains("AIza")));
        // Error kinds follow the status or message, as for HTTP errors.
        let kind = |p: &mut GeminiLive, body: &str| match p.parse(body).pop() {
            Some(LiveEvent::Error(e)) => e.kind,
            other => panic!("expected an error, got {other:?}"),
        };
        assert_eq!(
            kind(&mut p, r#"{"error":{"message":"API key not valid. Please pass a valid API key."}}"#),
            ProviderErrorKind::Auth
        );
        assert_eq!(
            kind(&mut p, r#"{"error":{"status":"PERMISSION_DENIED","message":"denied"}}"#),
            ProviderErrorKind::Forbidden
        );
        assert_eq!(
            kind(&mut p, r#"{"error":{"status":"RESOURCE_EXHAUSTED","message":"You exceeded your current quota"}}"#),
            ProviderErrorKind::Quota
        );
        assert_eq!(
            kind(&mut p, r#"{"error":{"status":"RESOURCE_EXHAUSTED","message":"Too many requests"}}"#),
            ProviderErrorKind::RateLimited
        );
        assert_eq!(
            kind(&mut p, r#"{"error":{"status":"NOT_FOUND","message":"models/x is not found"}}"#),
            ProviderErrorKind::ModelUnavailable
        );
        assert_eq!(kind(&mut p, r#"{"error":{"message":"Invalid value at setup"}}"#), ProviderErrorKind::BadRequest);
    }

    #[test]
    fn several_languages_are_hints_and_the_detected_one_is_reported() {
        let opts = TranscriptionOptions::new("hi-IN, en-IN", vec![]);
        let mut g = GeminiLive::new("k".into(), "gemini-transcribe-live-1".into(), &opts);
        let m: Value = serde_json::from_str(&g.setup_messages()[0]).unwrap();
        assert_eq!(m["setup"]["inputAudioTranscription"]["languageCodes"], json!(["hi-IN", "en-IN"]));
        let ev = g.parse(r#"{"serverContent":{"inputTranscription":{"text":"Hello.","languageCode":"en-IN"}}}"#);
        assert!(matches!(&ev[0], LiveEvent::Language(l) if l == "en-IN"));
        assert!(ev.iter().any(|e| matches!(e, LiveEvent::Final { text, .. } if text == "Hello.")));
        assert!(unsuitable("antigravity-preview-09-2026") && !unsuitable("gemini-3.6-flash"));
    }

    #[test]
    fn extracts_generate_content_text() {
        let v: Value = serde_json::from_str(
            r#"{"candidates":[{"content":{"parts":[{"text":"Hello "},{"text":"there."}]},"finishReason":"STOP"}]}"#,
        )
        .unwrap();
        assert_eq!(extract_text(&v).unwrap(), "Hello there.");
        let blocked: Value = serde_json::from_str(r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#).unwrap();
        assert_eq!(extract_text(&blocked).unwrap_err().kind, ProviderErrorKind::Refused);
    }

    #[test]
    fn speaker_requests_carry_samples_before_the_part() {
        use crate::transcription::speakers::Voice;
        let opts = TranscriptionOptions::new("", vec![]);
        let plain = file_body(b"RIFF", &opts, None);
        let parts = plain["contents"][0]["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts[0]["text"].as_str().unwrap().contains("without timestamps or speaker names"));
        let voice = |name: &str, sample| Voice { name: name.into(), sample };
        let known = Known {
            voices: vec![voice("Speaker 1", vec![0; 64]), voice("Speaker 2", vec![])],
            tail: "Speaker 2: so".into(),
        };
        let body = file_body(b"RIFF", &opts, Some(&known));
        let parts = body["contents"][0]["parts"].as_array().unwrap();
        // Rules, "sample of", the sample, "the audio to transcribe", the part.
        assert_eq!(parts.len(), 5);
        assert!(parts[0]["text"].as_str().unwrap().contains("beginning with Speaker 3"));
        assert!(parts[1]["text"].as_str().unwrap().contains("Speaker 1"));
        assert!(parts[2]["inlineData"]["data"].as_str().unwrap().len() > 100);
    }

    /// A meeting with the most voices still fits in one request (20 MB).
    #[test]
    fn a_full_meeting_part_stays_below_the_limit() {
        let part = FILE_CHUNK_SECS as usize * 32_000;
        let samples = 20 * 4 * 32_000;
        assert!((part + samples) * 4 / 3 < 20_000_000);
    }
}
