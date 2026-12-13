//! Providers with an OpenAI-compatible REST API: Groq (files, text), OpenRouter (text) and Qwen text models.
//! Only documented endpoints are used. Shapes read 2026-12-12 from console.groq.com/docs, openrouter.ai/docs and
//! docs.qwencloud.com.

use std::time::Duration;

use serde_json::{json, Value};

use super::http::{client, send_json, ModelInfo};
use super::types::{FileTranscription, ProviderError, ProviderErrorKind, TranscriptionOptions};

pub const GROQ_BASE: &str = "https://api.groq.com/openai/v1";
pub const OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1";
/// Groq's free tier accepts 25 MB per file; 10 min of 16 kHz PCM16 is 19.2 MB.
pub const GROQ_CHUNK_SECS: u32 = 600;

pub async fn list_groq_models(key: &str) -> Result<Vec<ModelInfo>, ProviderError> {
    let req = client().get(format!("{GROQ_BASE}/models")).bearer_auth(key).timeout(Duration::from_secs(20));
    parse_models("groq", &send_json("groq", req).await?)
}

/// The model list alone does not prove a key, so the key is checked first through the documented key endpoint.
pub async fn list_openrouter_models(key: &str) -> Result<Vec<ModelInfo>, ProviderError> {
    let get = |path: &str| {
        client().get(format!("{OPENROUTER_BASE}/{path}")).bearer_auth(key).timeout(Duration::from_secs(30))
    };
    send_json("openrouter", get("key")).await?;
    parse_models("openrouter", &send_json("openrouter", get("models?output_modalities=text&limit=1000")).await?)
}

fn parse_models(provider: &str, v: &Value) -> Result<Vec<ModelInfo>, ProviderError> {
    let data = v["data"].as_array().ok_or_else(|| ProviderError::malformed(provider, "models list"))?;
    let mut out: Vec<ModelInfo> = data
        .iter()
        .filter_map(|m| {
            let id = m["id"].as_str()?;
            let l = id.to_lowercase();
            let uses = if provider == "openrouter" {
                // The request already asked for text-output models only.
                vec!["text"]
            } else if l.contains("whisper") {
                vec!["file"]
            } else if super::registry::is_known(provider, id, "text") {
                vec!["text"]
            } else {
                vec![]
            };
            let zero = |k: &str| m["pricing"][k].as_str().and_then(|p| p.parse::<f64>().ok()) == Some(0.0);
            let free = provider == "openrouter" && (id.ends_with(":free") || (zero("prompt") && zero("completion")));
            Some(ModelInfo { id: id.to_string(), uses, free })
        })
        .collect();
    out.sort_by(|a, b| b.free.cmp(&a.free).then_with(|| a.id.cmp(&b.id)));
    Ok(out)
}

/// Chat completion used for text enhancement.
pub async fn chat(
    provider: &str,
    base: &str,
    key: &str,
    model: &str,
    system: &str,
    user: &str,
) -> Result<String, ProviderError> {
    let mut body = json!({
        "model": model,
        "messages": [{ "role": "system", "content": system }, { "role": "user", "content": user }],
        "stream": false
    });
    if provider == super::hosted::CLOUDFLARE {
        // Without this, its models stop after a few sentences.
        body["max_tokens"] = json!(8000);
    }
    if provider == "groq" && model.starts_with("openai/gpt-oss") {
        // Correcting a sentence needs no long thinking.
        body["reasoning_effort"] = json!("low");
    }
    let req = client()
        .post(format!("{base}/chat/completions"))
        .bearer_auth(key)
        .timeout(Duration::from_secs(300))
        .json(&body);
    parse_chat(provider, &send_json(provider, req).await?)
}

fn parse_chat(provider: &str, v: &Value) -> Result<String, ProviderError> {
    // OpenRouter can report an upstream failure inside a 200 response.
    if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
        let status = e["code"].as_u64().and_then(|c| u16::try_from(c).ok()).unwrap_or(502);
        return Err(ProviderError::from_status(provider, status, &v.to_string()));
    }
    let choice = &v["choices"][0];
    let text = choice["message"]["content"].as_str().unwrap_or("");
    // Some open models write what they think into the answer.
    let text = text.rsplit_once("</think>").map_or(text, |(_, answer)| answer).trim();
    if text.is_empty() {
        let refused = choice["finish_reason"] == "content_filter";
        return Err(if refused {
            ProviderError::new(provider, ProviderErrorKind::Refused, "The model declined this request.")
        } else {
            ProviderError::malformed(provider, "the model returned no text")
        });
    }
    if choice["finish_reason"] == "length" {
        return Err(ProviderError::new(
            provider,
            ProviderErrorKind::PayloadTooLarge,
            "The model ran out of room before finishing. Enhance a shorter selection or choose another model.",
        ));
    }
    Ok(text.to_string())
}

pub async fn groq_transcribe(
    key: &str,
    model: &str,
    wav: Vec<u8>,
    opts: &TranscriptionOptions,
) -> Result<FileTranscription, ProviderError> {
    let part = reqwest::multipart::Part::bytes(wav)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|_| ProviderError::new("groq", ProviderErrorKind::BadRequest, "invalid upload"))?;
    let mut form = reqwest::multipart::Form::new()
        .part("file", part)
        .text("model", model.to_string())
        .text("response_format", "verbose_json")
        .text("timestamp_granularities[]", "segment");
    if let Some(l) = opts.language.as_deref().and_then(|l| l.split(['-', '_']).next()).filter(|l| !l.is_empty()) {
        form = form.text("language", l.to_lowercase());
    }
    if !opts.vocabulary.is_empty() {
        form = form.text("prompt", vocabulary_prompt(&opts.vocabulary));
    }
    let req = client()
        .post(format!("{GROQ_BASE}/audio/transcriptions"))
        .bearer_auth(key)
        .timeout(Duration::from_secs(600))
        .multipart(form);
    super::openai::parse_file_response("groq", &send_json("groq", req).await?)
}

/// Whisper prompts are limited to 224 tokens, so only as many terms as safely fit are sent.
pub(super) fn vocabulary_prompt(words: &[String]) -> String {
    let mut s = String::from("Vocabulary: ");
    for w in words {
        if s.len() + w.len() > 400 {
            break;
        }
        s.push_str(w);
        s.push_str(", ");
    }
    s.trim_end_matches(", ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groq_models_are_classified_and_unknown_ones_stay_unclassified() {
        let v = json!({"data":[{"id":"whisper-large-v3-turbo"},{"id":"openai/gpt-oss-120b"},{"id":"brand-new-model"}]});
        let m = parse_models("groq", &v).unwrap();
        let uses = |id: &str| m.iter().find(|x| x.id == id).unwrap().uses.clone();
        assert_eq!(uses("whisper-large-v3-turbo"), vec!["file"]);
        assert_eq!(uses("openai/gpt-oss-120b"), vec!["text"]);
        assert!(uses("brand-new-model").is_empty());
        assert!(m.iter().all(|x| !x.uses.contains(&"live")), "Groq documents no live transcription");
    }

    #[test]
    fn openrouter_free_models_come_first_and_are_marked() {
        let v = json!({"data":[
            {"id":"a/paid","pricing":{"prompt":"0.00003","completion":"0.00006"}},
            {"id":"z/model:free","pricing":{"prompt":"0","completion":"0"}},
            {"id":"b/unknown"}]});
        let m = parse_models("openrouter", &v).unwrap();
        assert_eq!((m[0].id.as_str(), m[0].free), ("z/model:free", true));
        assert!(!m[1].free && !m[2].free, "an unknown price is never called free");
    }

    #[test]
    fn chat_answers_errors_and_truncation() {
        let ok = json!({"choices":[{"finish_reason":"stop","message":{"content":" Clean. "}}]});
        assert_eq!(parse_chat("groq", &ok).unwrap(), "Clean.");
        let thought = json!({"choices":[{"message":{"content":"<think>Hm.</think>\n\nClean."}}]});
        assert_eq!(parse_chat("cloudflare", &thought).unwrap(), "Clean.");
        let up = json!({"error":{"code":429,"message":"Rate limit exceeded: free-models-per-day"}});
        assert_eq!(parse_chat("openrouter", &up).unwrap_err().kind, ProviderErrorKind::RateLimited);
        let cut = json!({"choices":[{"finish_reason":"length","message":{"content":"half"}}]});
        assert!(parse_chat("groq", &cut).is_err(), "a cut-off rewrite must not replace a transcript");
        assert!(parse_chat("groq", &json!({"choices":[]})).is_err());
    }

    #[test]
    fn vocabulary_is_bounded() {
        let words: Vec<String> = (0..200).map(|i| format!("term{i:04}")).collect();
        assert!(vocabulary_prompt(&words).len() <= 410);
    }
}
