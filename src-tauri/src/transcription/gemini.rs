//! Google Gemini adapter (Gemini Developer API with a standard API key).
//! * Live: Live API WebSocket `BidiGenerateContent`, dedicated model `gemini-transcribe-live-1`,
//!   setup with `inputAudioTranscription`, wait for `setupComplete`, then
//!   `realtimeInput.audio` (PCM16 mono 16 kHz, ~100 ms chunks). Interim text arrives in
//!   `serverContent.interimInputTranscription`, finalized text in `serverContent.inputTranscription`.
//!   The server sends its JSON in binary WebSocket frames; `session::decode` reads both kinds.
//!   Connections last up to ~10 minutes; `goAway` + `sessionResumption` handles are used to resume.
//! * File: `models/{model}:generateContent` with inline audio. General models get written instructions;
//!   `gemini-transcribe-1`, made for this, takes options instead and returns the time of every word
//!   (https://ai.google.dev/gemini-api/docs, read 2026-12-12). When a model is at its limit, the job queue goes on with
//!   the next of `FILE_MODELS` and says so.

use base64::Engine;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use super::http::{client, send_json, ModelInfo, GEMINI_BASE};
use super::protocol::{build_request, LiveEvent, LiveProtocol};
use super::speakers::{self, Known};
use super::types::{FileTranscription, ProviderError, ProviderErrorKind, TimedSegment, TranscriptionOptions};

const P: &str = "gemini";
pub const LIVE_RATE: u32 = 16_000;
/// Inline requests are limited to 20 MB total; 5 min of 16 kHz PCM16 is ~9.6 MB (~12.8 MB base64).
pub const FILE_CHUNK_SECS: u32 = 300;
/// Google's model for audio files. Its free tier has its own limit of 300 requests a day.
pub const TRANSCRIBER: &str = "gemini-transcribe-1";
/// Models that can do a file when the chosen one is at its limit, best first. All have a free tier of their own.
const FILE_MODELS: &[&str] = &[TRANSCRIBER, "gemini-3.6-flash", "gemini-3.5-flash-lite"];
/// Between a voice sample and what follows it.
const SAMPLE_GAP_MS: i64 = 700;

/// The chosen model, then those that can take over.
pub fn file_models(chosen: &str) -> Vec<&str> {
    let others = FILE_MODELS.iter().copied().filter(|m| *m != chosen);
    std::iter::once(chosen).filter(|m| !m.is_empty()).chain(others).collect()
}

/// A model that takes audio and options, but no written instructions.
fn is_transcriber(model: &str) -> bool {
    let m = model.to_lowercase();
    m.contains("transcribe") && !m.contains("live")
}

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
    let send = |body: Value| {
        let req = client()
            .post(format!("{GEMINI_BASE}/models/{model}:generateContent"))
            .header("x-goog-api-key", key)
            .timeout(std::time::Duration::from_secs(600))
            .json(&body);
        send_json(P, req)
    };
    if is_transcriber(model) {
        let pcm = crate::audio::wav::pcm_of(&wav);
        let voices = Samples::new(known);
        let v = send(transcriber_body(&voices.before(pcm), opts, known.is_some())).await?;
        if let Some(done) = read_transcriber(&v, &voices, known)? {
            return Ok(done);
        }
        // Without word times the samples cannot be told from the recording: once more without them.
        let none = Samples::new(None);
        let v = send(transcriber_body(&none.before(pcm), opts, known.is_some())).await?;
        return read_transcriber(&v, &none, known)?.ok_or_else(|| ProviderError::malformed(P, "no transcript"));
    }
    let body = file_body(&wav, opts, known);
    drop(wav);
    let v = send(body).await?;
    let text = extract_text(&v)?;
    let turns = if known.is_some() { speakers::parse(&text) } else { Vec::new() };
    let text = if known.is_some() { speakers::write(&turns) } else { text };
    Ok(FileTranscription { text, segments: Vec::new(), language: None, turns })
}

/// Short samples of the voices known so far. `gemini-transcribe-1` takes no explanations, so they are put in front of the
/// recording, and the labels it gives them there say who is who in the rest.
struct Samples {
    /// Name, start and end (ms) of each sample.
    voices: Vec<(String, i64, i64)>,
    pcm: Vec<u8>,
}

impl Samples {
    fn new(known: Option<&Known>) -> Self {
        const BYTES_PER_MS: i64 = LIVE_RATE as i64 * 2 / 1000;
        let mut s = Samples { voices: Vec::new(), pcm: Vec::new() };
        for v in known.iter().flat_map(|k| k.samples()) {
            let from = s.length_ms();
            s.pcm.extend_from_slice(&v.sample);
            s.voices.push((v.name.clone(), from, s.length_ms()));
            s.pcm.resize(s.pcm.len() + (SAMPLE_GAP_MS * BYTES_PER_MS) as usize, 0);
        }
        s
    }

    fn length_ms(&self) -> i64 {
        self.pcm.len() as i64 * 1000 / (LIVE_RATE as i64 * 2)
    }

    fn before(&self, pcm: &[u8]) -> Vec<u8> {
        crate::audio::wav::wav_bytes(&[self.pcm.as_slice(), pcm].concat(), LIVE_RATE)
    }

    fn voice_at(&self, ms: i64) -> Option<&str> {
        self.voices.iter().find(|(_, from, to)| (*from..*to).contains(&ms)).map(|(name, _, _)| name.as_str())
    }
}

fn transcriber_body(wav: &[u8], opts: &TranscriptionOptions, speakers: bool) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(wav);
    let mut config = json!({ "mode": "VERBATIM", "wordTimestamp": true });
    if speakers {
        config["diarization"] = json!(true);
    }
    // Left out, the model finds the languages itself, also when they change inside a sentence.
    if !opts.languages.is_empty() {
        config["languageCodes"] = json!(opts.languages);
    }
    if !opts.vocabulary.is_empty() {
        config["customVocabulary"] = json!(opts.vocabulary);
    }
    json!({
        "contents": [{ "role": "user", "parts": [{ "inlineData": { "mimeType": "audio/wav", "data": data } }] }],
        "generationConfig": { "audioTranscriptionConfig": config }
    })
}

/// "1.250s" as milliseconds.
fn offset_ms(v: &Value) -> Option<i64> {
    let seconds: f64 = v.as_str()?.strip_suffix('s')?.parse().ok()?;
    seconds.is_finite().then(|| (seconds * 1000.0).round() as i64)
}

/// A subtitle is ended by a pause or after this long.
const SUBTITLE_MS: i64 = 6_000;
const SUBTITLE_PAUSE_MS: i64 = 1_200;

/// What one person says, with the place of every word in the text: `(from, to, start ms, end ms)`.
struct Speech {
    label: String,
    text: String,
    words: Vec<(usize, usize, i64, i64)>,
}

fn speeches(v: &Value) -> Vec<Speech> {
    let parts = v["candidates"][0]["content"]["parts"].as_array();
    let read = |p: &Value| {
        let t = &p["audioTranscription"];
        let text = t["text"].as_str().or(p["text"].as_str())?.trim().to_string();
        let mut words = Vec::new();
        let mut at = 0;
        for w in t["words"].as_array().into_iter().flatten() {
            let (Some(word), Some(start)) = (w["word"].as_str().map(str::trim), offset_ms(&w["startOffset"])) else {
                continue;
            };
            let Some(found) = text[at..].find(word).filter(|_| !word.is_empty()) else { continue };
            let end = offset_ms(&w["endOffset"]).unwrap_or(start);
            words.push((at + found, at + found + word.len(), start, end.max(start)));
            at += found + word.len();
        }
        let label = t["speakerLabel"].as_str().unwrap_or("").to_string();
        (!text.is_empty()).then_some(Speech { label, text, words })
    };
    parts.into_iter().flatten().filter_map(read).collect()
}

/// `None`: the answer cannot be separated from the voice samples in front of the recording.
fn read_transcriber(
    v: &Value,
    samples: &Samples,
    known: Option<&Known>,
) -> Result<Option<FileTranscription>, ProviderError> {
    // Blocked, refused or empty answers are told apart there.
    extract_text(v)?;
    let mut all = speeches(v);
    let start = samples.length_ms();
    let mut names: Vec<(String, String)> = Vec::new();
    if start > 0 {
        if all.iter().any(|s| s.words.is_empty()) {
            return Ok(None);
        }
        for s in &mut all {
            let inside = s.words.iter().take_while(|w| w.2 < start - SAMPLE_GAP_MS / 2).count();
            for w in &s.words[..inside] {
                if let Some(name) = samples.voice_at((w.2 + w.3) / 2) {
                    let taken = names.iter().any(|(label, n)| *label == s.label || n == name);
                    if !taken {
                        names.push((s.label.clone(), name.to_string()));
                    }
                }
            }
            // The recording begins after the last word of the samples.
            let cut = s.words.get(inside).map_or(s.text.len(), |w| w.0);
            let cut = if inside == 0 { 0 } else { cut };
            s.text.drain(..cut);
            s.words.drain(..inside);
            for w in &mut s.words {
                *w = (w.0 - cut, w.1 - cut, (w.2 - start).max(0), (w.3 - start).max(0));
            }
        }
        all.retain(|s| !s.text.trim().is_empty());
    }
    let mut next = known.map_or(1, Known::next_number);
    let mut name_of = |label: &str| match names.iter().find(|(l, _)| l == label) {
        Some((_, name)) => name.clone(),
        None => {
            let name = format!("Speaker {next}");
            next += 1;
            names.push((label.to_string(), name.clone()));
            name
        }
    };
    let mut turns = Vec::new();
    let mut segments = Vec::new();
    let mut timed = true;
    for s in &all {
        let speaker = known.map(|_| name_of(&s.label));
        timed &= !s.words.is_empty();
        segments.extend(subtitles(s, speaker.as_deref()));
        if let Some(speaker) = speaker {
            turns.push(speakers::Turn { speaker, text: s.text.trim().into(), at_ms: s.words.first().map(|w| w.2) });
        }
    }
    if !timed {
        segments.clear();
    }
    let text = if known.is_some() {
        speakers::write(&turns)
    } else {
        all.iter().map(|s| s.text.trim()).collect::<Vec<_>>().join(" ")
    };
    Ok(Some(FileTranscription { text, segments, language: None, turns }))
}

/// Cuts a speech into subtitles at sentence ends, pauses and after a few seconds.
fn subtitles(s: &Speech, speaker: Option<&str>) -> Vec<TimedSegment> {
    let mut out = Vec::new();
    let mut first = 0;
    for i in 0..s.words.len() {
        let next = s.words.get(i + 1);
        let until = next.map_or(s.text.len(), |n| n.0);
        let ends = s.text[..until].trim_end().ends_with(['.', '?', '!', '।', '…', '。', '？', '！']);
        let pause = next.is_some_and(|n| n.2 - s.words[i].3 >= SUBTITLE_PAUSE_MS);
        let long = s.words[i].3 - s.words[first].2 >= SUBTITLE_MS;
        if next.is_none() || ends || pause || long {
            let from = if first == 0 { 0 } else { s.words[first].0 };
            let text = s.text[from..until].trim();
            if !text.is_empty() {
                out.push(TimedSegment {
                    text: text.into(),
                    start_ms: s.words[first].2,
                    end_ms: s.words[i].3,
                    speaker: speaker.map(String::from),
                });
            }
            first = i + 1;
        }
    }
    out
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
    /// The app says where a phrase ends. `false`: the server decides, as it did until version 1.5.0.
    pub(super) own_pauses: bool,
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
            own_pauses: true,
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
        // Words of an earlier connection that never became final must not share their number with new ones.
        if !std::mem::take(&mut self.interim).is_empty() {
            self.turn += 1;
        }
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
        let mut msg = json!({
            "setup": {
                "model": format!("models/{}", self.model),
                "generationConfig": { "responseModalities": ["TEXT"] },
                "inputAudioTranscription": transcription,
                "sessionResumption": resumption
            }
        });
        if self.own_pauses {
            msg["setup"]["realtimeInputConfig"] = json!({ "automaticActivityDetection": { "disabled": true } });
        }
        vec![msg.to_string()]
    }
    fn opening_messages(&self) -> Vec<String> {
        if self.own_pauses {
            vec![json!({ "realtimeInput": { "activityStart": {} } }).to_string()]
        } else {
            vec![]
        }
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
    /// Documented for an on-device pause detector: the server finalizes at once instead of waiting for its own silence
    /// time, and does not cut a sentence into pieces.
    fn pause_messages(&self) -> Vec<String> {
        self.end_messages(false)
    }
    fn end_messages(&self, _pending_speech: bool) -> Vec<String> {
        vec![if self.own_pauses {
            json!({ "realtimeInput": { "activityEnd": {} } }).to_string()
        } else {
            json!({ "realtimeInput": { "audioStreamEnd": true } }).to_string()
        }]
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
    use crate::transcription::speakers::Voice;

    /// Label, text, and each word with its start and end in seconds.
    type Part<'a> = (&'a str, &'a str, &'a [(&'a str, f64, f64)]);

    fn answer(parts: &[Part]) -> Value {
        let parts: Vec<Value> = parts
            .iter()
            .map(|(label, text, words)| {
                let words: Vec<Value> = words
                    .iter()
                    .map(|(w, a, b)| json!({ "word": w, "startOffset": format!("{a:.3}s"), "endOffset": format!("{b:.3}s") }))
                    .collect();
                json!({ "text": text, "audioTranscription": { "text": text, "speakerLabel": label, "languageCode": "en", "words": words } })
            })
            .collect();
        json!({ "candidates": [{ "content": { "parts": parts }, "finishReason": "STOP" }] })
    }

    #[test]
    fn the_transcriber_takes_options_instead_of_instructions() {
        assert!(is_transcriber(TRANSCRIBER) && !is_transcriber("gemini-transcribe-live-1"));
        assert!(!is_transcriber("gemini-3.6-flash"));
        assert_eq!(file_models("gemini-3.6-flash"), ["gemini-3.6-flash", TRANSCRIBER, "gemini-3.5-flash-lite"]);
        assert_eq!(file_models(TRANSCRIBER)[1], "gemini-3.6-flash");
        let opts = TranscriptionOptions::new("", vec!["Tauri".into()]);
        let b = transcriber_body(&[1, 2], &opts, true);
        let c = &b["generationConfig"]["audioTranscriptionConfig"];
        assert_eq!(
            (&c["mode"], &c["diarization"], &c["wordTimestamp"]),
            (&json!("VERBATIM"), &json!(true), &json!(true))
        );
        assert_eq!(c["customVocabulary"][0], "Tauri");
        assert!(c.get("languageCodes").is_none(), "left out: every language is detected");
        assert!(b["contents"][0]["parts"][0].get("text").is_none());
        assert_eq!(b["contents"][0]["parts"][0]["inlineData"]["mimeType"], "audio/wav");
        assert!(transcriber_body(&[], &opts, false)["generationConfig"]["audioTranscriptionConfig"]
            .get("diarization")
            .is_none());
    }

    #[test]
    fn the_transcribers_words_become_turns_and_subtitles() {
        let v = answer(&[
            (
                "spk:0",
                "Hello there. How are you?",
                &[("Hello", 0.1, 0.4), ("there.", 0.4, 0.8), ("How", 1.0, 1.1), ("are", 1.1, 1.2), ("you?", 1.2, 1.5)],
            ),
            ("spk:1", "ठीक हूँ।", &[("ठीक", 2.0, 2.3), ("हूँ।", 2.3, 2.6)]),
        ]);
        let none = Samples::new(None);
        let r = read_transcriber(&v, &none, Some(&Known::default())).unwrap().unwrap();
        assert_eq!(r.text, "Speaker 1: Hello there. How are you?\n\nSpeaker 2: ठीक हूँ।");
        let times: Vec<_> = r.segments.iter().map(|s| (s.text.as_str(), s.start_ms, s.end_ms)).collect();
        assert_eq!(times, [("Hello there.", 100, 800), ("How are you?", 1000, 1500), ("ठीक हूँ।", 2000, 2600)]);
        assert_eq!(r.segments[2].speaker.as_deref(), Some("Speaker 2"));
        // Not asked to tell the speakers apart.
        let r = read_transcriber(&v, &none, None).unwrap().unwrap();
        assert!(r.turns.is_empty() && r.text == "Hello there. How are you? ठीक हूँ।");
        // Times missing: the text is kept, subtitles are not made up.
        let v = json!({ "candidates": [{ "content": { "parts": [{ "text": "Only text." }] } }] });
        let r = read_transcriber(&v, &none, None).unwrap().unwrap();
        assert!(r.text == "Only text." && r.segments.is_empty());
    }

    #[test]
    fn voices_keep_their_names_in_later_parts() {
        let voice = |name: &str, ms: usize| Voice { name: name.into(), sample: vec![0; ms * 32] };
        let known = Known { voices: vec![voice("Speaker 1", 2000), voice("Speaker 2", 2000)], tail: String::new() };
        let samples = Samples::new(Some(&known));
        assert_eq!(samples.length_ms(), 5400);
        // The second voice speaks first in this part, right after its own sample; a new one follows.
        let v = answer(&[
            ("spk:0", "One sample.", &[("One", 0.2, 0.5), ("sample.", 0.5, 1.5)]),
            (
                "spk:1",
                "Two sample. Now me.",
                &[("Two", 2.9, 3.2), ("sample.", 3.2, 4.4), ("Now", 5.6, 5.9), ("me.", 5.9, 6.2)],
            ),
            ("spk:0", "Hello.", &[("Hello.", 7.0, 7.4)]),
            ("spk:2", "New here.", &[("New", 8.0, 8.2), ("here.", 8.2, 8.5)]),
        ]);
        let r = read_transcriber(&v, &samples, Some(&known)).unwrap().unwrap();
        assert_eq!(r.text, "Speaker 2: Now me.\n\nSpeaker 1: Hello.\n\nSpeaker 3: New here.");
        assert_eq!(r.turns[0].at_ms, Some(200), "times count from the start of the part");
        // Without times the samples cannot be taken out: ask again without them.
        let v = json!({ "candidates": [{ "content": { "parts": [{ "text": "One sample. Hello." }] } }] });
        assert!(read_transcriber(&v, &samples, Some(&known)).unwrap().is_none());
    }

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
        assert!(end["realtimeInput"]["activityEnd"].is_object());
        // The app marks the phrases itself, so the server must not.
        assert_eq!(setup["setup"]["realtimeInputConfig"]["automaticActivityDetection"]["disabled"], true);
        assert!(p.opening_messages()[0].contains("activityStart"));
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
