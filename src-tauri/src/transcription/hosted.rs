//! Hugging Face Inference Providers and Cloudflare Workers AI: files and text. Neither documents live recognition for
//! these models. Only documented endpoints are used. Shapes read 2026-12-13 from huggingface.co/docs/inference-providers
//! and developers.cloudflare.com (the published schemas of whisper-large-v3-turbo and the Model Search API).

use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};

use super::http::{client, send_json, ModelInfo};
use super::types::{FileTranscription, ProviderError, ProviderErrorKind, TranscriptionOptions};

pub const HF: &str = "huggingface";
pub const CLOUDFLARE: &str = "cloudflare";

pub const HF_BASE: &str = "https://router.huggingface.co/v1";
const HF_HUB: &str = "https://huggingface.co/api";
const CF_BASE: &str = "https://api.cloudflare.com/client/v4/accounts";

/// Hugging Face passes the file to a host with a limit of its own, which is not published. 5 min are 9.6 MB.
pub const HF_CHUNK_SECS: u32 = 300;
/// The sound travels as text inside the request, a third larger. 2 min are 5.1 MB.
pub const CF_CHUNK_SECS: u32 = 120;

/// The only speech model here with this request shape; the others of Cloudflare take other shapes.
const CF_SPEECH: &str = "@cf/openai/whisper-large-v3-turbo";

fn language(opts: &TranscriptionOptions) -> Option<String> {
    let l = opts.language.as_deref()?.split(['-', '_']).next()?.to_lowercase();
    (!l.is_empty()).then_some(l)
}

// ---------- Hugging Face ----------

/// The list of text models is public, so the token is checked first.
pub async fn list_hf_models(key: &str) -> Result<Vec<ModelInfo>, ProviderError> {
    let get = |url: String| client().get(url).bearer_auth(key).timeout(Duration::from_secs(30));
    send_json(HF, get(format!("{HF_HUB}/whoami-v2"))).await?;
    let text = send_json(HF, get(format!("{HF_BASE}/models"))).await?;
    let speech = format!("{HF_HUB}/models?inference_provider=all&pipeline_tag=automatic-speech-recognition&limit=100");
    hf_models(&text, &send_json(HF, get(speech)).await?)
}

fn hf_models(text: &Value, speech: &Value) -> Result<Vec<ModelInfo>, ProviderError> {
    let text = text["data"].as_array().ok_or_else(|| ProviderError::malformed(HF, "models list"))?;
    let speech = speech.as_array().ok_or_else(|| ProviderError::malformed(HF, "speech models list"))?;
    let writes = |m: &&Value| {
        let out = m["architecture"]["output_modalities"].as_array();
        out.map_or(true, |kinds| kinds.iter().any(|k| k == "text"))
    };
    let info = |m: &Value, uses| {
        let id = m["id"].as_str()?.to_string();
        Some(ModelInfo { id, uses: vec![uses], free: false })
    };
    let mut out: Vec<ModelInfo> = speech.iter().filter_map(|m| info(m, "file")).collect();
    out.extend(text.iter().filter(writes).filter_map(|m| info(m, "text")));
    Ok(out)
}

pub async fn hf_transcribe(
    key: &str,
    model: &str,
    wav: Vec<u8>,
    opts: &TranscriptionOptions,
) -> Result<FileTranscription, ProviderError> {
    hf_transcribe_at(HF_BASE, key, model, wav, opts).await
}

async fn hf_transcribe_at(
    base: &str,
    key: &str,
    model: &str,
    wav: Vec<u8>,
    opts: &TranscriptionOptions,
) -> Result<FileTranscription, ProviderError> {
    let ask = |times: bool, wav: Vec<u8>| async move {
        let part = reqwest::multipart::Part::bytes(wav)
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|_| ProviderError::new(HF, ProviderErrorKind::BadRequest, "invalid upload"))?;
        let mut form = reqwest::multipart::Form::new().part("file", part).text("model", model.to_string());
        if times {
            form = form.text("response_format", "verbose_json").text("timestamp_granularities[]", "segment");
        }
        if let Some(l) = language(opts) {
            form = form.text("language", l);
        }
        let req = client()
            .post(format!("{base}/audio/transcriptions"))
            .bearer_auth(key)
            .timeout(Duration::from_secs(600))
            .multipart(form);
        super::openai::parse_file_response(HF, &send_json(HF, req).await?)
    };
    // Times depend on the model and its host. Without them there is still a transcript, only no subtitles.
    match ask(true, wav.clone()).await {
        Err(e) if e.kind == ProviderErrorKind::BadRequest => ask(false, wav).await,
        other => other,
    }
}

// ---------- Cloudflare ----------

/// An account ID as the dashboard shows it; "" when it is something else. It becomes part of the address.
pub fn account_id(s: &str) -> String {
    let s = s.trim().to_ascii_lowercase();
    let ok = s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        s
    } else {
        String::new()
    }
}

fn account(s: &str) -> Result<String, ProviderError> {
    let id = account_id(s);
    if id.is_empty() {
        return Err(ProviderError::new(
            CLOUDFLARE,
            ProviderErrorKind::NotConfigured,
            "Enter your Cloudflare account ID under AI Providers. It has 32 letters and digits.",
        ));
    }
    Ok(id)
}

/// Where the text models answer, in the same form as OpenAI's.
pub fn cf_chat_base(account_id: &str) -> Result<String, ProviderError> {
    Ok(format!("{CF_BASE}/{}/ai/v1", account(account_id)?))
}

/// Needs the right token and the right account, so it proves both.
pub async fn list_cf_models(key: &str, account_id: &str) -> Result<Vec<ModelInfo>, ProviderError> {
    let id = account(account_id)?;
    let mut out = Vec::new();
    for page in 1..=5 {
        let url = format!("{CF_BASE}/{id}/ai/models/search?per_page=100&page={page}");
        let req = client().get(url).bearer_auth(key).timeout(Duration::from_secs(30));
        let v = send_json(CLOUDFLARE, req).await?;
        let got = v["result"].as_array().map_or(0, Vec::len);
        out.extend(cf_models(&v)?);
        if got < 100 {
            break;
        }
    }
    Ok(out)
}

fn cf_models(v: &Value) -> Result<Vec<ModelInfo>, ProviderError> {
    let list = v["result"].as_array().ok_or_else(|| ProviderError::malformed(CLOUDFLARE, "models list"))?;
    let models = list.iter().filter_map(|m| {
        let id = m["name"].as_str()?;
        let uses = match m["task"]["name"].as_str().unwrap_or("") {
            "Text Generation" => vec!["text"],
            _ if id == CF_SPEECH => vec!["file"],
            _ => vec![],
        };
        Some(ModelInfo { id: id.to_string(), uses, free: false })
    });
    Ok(models.collect())
}

pub async fn cf_transcribe(
    key: &str,
    account_id: &str,
    model: &str,
    wav: &[u8],
    opts: &TranscriptionOptions,
) -> Result<FileTranscription, ProviderError> {
    let base = format!("{CF_BASE}/{}/ai/run", account(account_id)?);
    cf_transcribe_at(&base, key, model, wav, opts).await
}

async fn cf_transcribe_at(
    base: &str,
    key: &str,
    model: &str,
    wav: &[u8],
    opts: &TranscriptionOptions,
) -> Result<FileTranscription, ProviderError> {
    // The model is part of the address, so it can only be the one this request is made for.
    if model != CF_SPEECH {
        return Err(ProviderError::new(
            CLOUDFLARE,
            ProviderErrorKind::ModelUnavailable,
            format!("This app can use {CF_SPEECH} for files. Choose it under AI Providers."),
        ));
    }
    let mut body = json!({ "audio": STANDARD.encode(wav), "task": "transcribe", "vad_filter": true });
    if let Some(l) = language(opts) {
        body["language"] = json!(l);
    }
    if !opts.vocabulary.is_empty() {
        body["initial_prompt"] = json!(super::compat::vocabulary_prompt(&opts.vocabulary));
    }
    let req =
        client().post(format!("{base}/{CF_SPEECH}")).bearer_auth(key).timeout(Duration::from_secs(600)).json(&body);
    let v = send_json(CLOUDFLARE, req).await?;
    let mut out = super::openai::parse_file_response(CLOUDFLARE, &v["result"])?;
    out.language = v["result"]["transcription_info"]["language"].as_str().map(String::from);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::http::mock_server_tests::serve;
    use super::*;

    const ID: &str = "0123456789abcdef0123456789ABCDEF";

    #[test]
    fn only_a_real_account_id_gets_into_the_address() {
        assert_eq!(account_id(&format!(" {ID} ")), ID.to_lowercase());
        for bad in ["", "../../evil", "0123456789abcdef0123456789abcde", "0123456789abcdef0123456789abcde/"] {
            assert_eq!(account_id(bad), "");
            assert_eq!(cf_chat_base(bad).unwrap_err().kind, ProviderErrorKind::NotConfigured);
        }
        assert!(cf_chat_base(ID).unwrap().starts_with("https://api.cloudflare.com/client/v4/accounts/0123"));
    }

    #[test]
    fn models_are_sorted_by_what_they_can_do() {
        let text = json!({"data":[
            {"id":"a/writer","architecture":{"output_modalities":["text"]}},
            {"id":"a/painter","architecture":{"output_modalities":["image"]}}]});
        let m = hf_models(&text, &json!([{"id":"openai/whisper-large-v3"}])).unwrap();
        let found: Vec<_> = m.iter().map(|m| (m.id.as_str(), m.uses[0])).collect();
        assert_eq!(found, [("openai/whisper-large-v3", "file"), ("a/writer", "text")]);
        let v = json!({"result":[
            {"name":CF_SPEECH,"task":{"name":"Automatic Speech Recognition"}},
            {"name":"@cf/openai/whisper","task":{"name":"Automatic Speech Recognition"}},
            {"name":"@cf/zai-org/glm-4.7-flash","task":{"name":"Text Generation"}}]});
        let m = cf_models(&v).unwrap();
        assert_eq!(m[0].uses, ["file"]);
        assert!(m[1].uses.is_empty(), "another request shape is never offered");
        assert_eq!(m[2].uses, ["text"]);
        assert!(cf_models(&json!({})).is_err());
    }

    #[tokio::test]
    async fn hugging_face_goes_on_without_times_if_the_host_has_none() {
        let (url, hits) = serve(vec![
            (200, r#"{"text":" Hello. ","segments":[{"start":0.0,"end":1.5,"text":" Hello."}]}"#),
            (422, r#"{"error":"response_format is not supported"}"#),
            (200, r#"{"text":"Hello."}"#),
            (401, r#"{"error":"Invalid username or password."}"#),
        ]);
        let o = TranscriptionOptions::new("hi-IN", vec![]);
        let a = hf_transcribe_at(&url, "k", "m", vec![0; 100], &o).await.unwrap();
        assert_eq!((a.text.as_str(), a.segments[0].end_ms), ("Hello.", 1500));
        let b = hf_transcribe_at(&url, "k", "m", vec![0; 100], &o).await.unwrap();
        assert!(b.segments.is_empty() && b.text == "Hello.");
        let e = hf_transcribe_at(&url, "k", "m", vec![0; 100], &o).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Auth);
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 4, "a rejected key is not asked about twice");
    }

    #[tokio::test]
    async fn cloudflare_answers_and_limits_are_understood() {
        let (url, _) = serve(vec![
            (
                200,
                r#"{"success":true,"result":{"text":"नमस्ते","transcription_info":{"language":"hi"},
                    "segments":[{"start":0.5,"end":2.0,"text":"नमस्ते","words":[]}]}}"#,
            ),
            (400, r#"{"success":false,"errors":[{"code":9106,"message":"Authentication failed (status: 400)"}]}"#),
            (
                429,
                r#"{"errors":[{"code":3036,"message":"You have used up your daily free allocation of 10,000 neurons"}]}"#,
            ),
        ]);
        let o = TranscriptionOptions::default();
        let a = cf_transcribe_at(&url, "k", CF_SPEECH, &[0; 100], &o).await.unwrap();
        assert_eq!((a.text.as_str(), a.language.as_deref(), a.segments[0].start_ms), ("नमस्ते", Some("hi"), 500));
        let e = cf_transcribe_at(&url, "k", CF_SPEECH, &[0; 100], &o).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Auth);
        let e = cf_transcribe_at(&url, "k", CF_SPEECH, &[0; 100], &o).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::Quota, "{}", e.message);
        let e = cf_transcribe_at(&url, "k", "@cf/../x", &[0; 100], &o).await.unwrap_err();
        assert_eq!(e.kind, ProviderErrorKind::ModelUnavailable, "no other address can be reached");
    }
}
