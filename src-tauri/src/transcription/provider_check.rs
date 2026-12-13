//! Reaches every provider at its real address, as the app does. Ignored by default: it needs the internet.
//! With a made-up key this proves the address, the form of the request and that the refusal is understood. It does not
//! prove that a real key works. For providers with a saved key, the app's own connection test runs (a list of models).

use super::types::{ProviderError, TranscriptionOptions};
use super::{chatgpt, compat, enhancement, gemini, hosted, openai, qwen};
use crate::security::{has_key, require_key, SecretProvider};

const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";

/// A quarter of a second of silence.
fn silence() -> Vec<u8> {
    crate::audio::wav::wav_bytes(&[0u8; 8000], 16_000)
}

fn told<T>(what: &str, r: Result<T, ProviderError>) {
    match r {
        Ok(_) => println!("  {what}: accepted"),
        Err(e) => println!("  {what}: {} | {}", e.kind.as_str(), e.message),
    }
}

#[tokio::test]
#[ignore = "reaches the real providers"]
async fn every_provider_answers() {
    let o = TranscriptionOptions::default();
    for p in SecretProvider::all() {
        let id = p.as_str();
        println!("{id}");
        if p != SecretProvider::Chatgpt {
            let key = match p {
                SecretProvider::Huggingface => "hf_0000000000000000000000000000000000",
                SecretProvider::Gemini => "AIza00000000000000000000000000000000000",
                _ => "sk-0000000000000000000000000000000000000000",
            };
            let model = crate::storage::settings::AppSettings::default().ai.model_for(id, "text").to_string();
            let model = if model.is_empty() { "gpt-4.1-mini".into() } else { model };
            told(
                "text, made-up key",
                enhancement::request(
                    id,
                    key,
                    &model,
                    "Say hi.",
                    "hi",
                    None,
                    if p == SecretProvider::Cloudflare { ACCOUNT } else { "intl" },
                    true,
                )
                .await,
            );
            match p {
                SecretProvider::Openai => {
                    told("file, made-up key", openai::transcribe_file(key, "gpt-transcribe", silence(), &o).await)
                }
                SecretProvider::Groq => told(
                    "file, made-up key",
                    compat::groq_transcribe(key, "whisper-large-v3-turbo", silence(), &o).await,
                ),
                SecretProvider::Qwen => told(
                    "file, made-up key",
                    qwen::transcribe_file(key, "qwen3-asr-flash", silence(), &o, "intl").await,
                ),
                SecretProvider::Huggingface => told(
                    "file, made-up key",
                    hosted::hf_transcribe(key, "openai/whisper-large-v3", silence(), &o).await,
                ),
                SecretProvider::Cloudflare => told(
                    "file, made-up key",
                    hosted::cf_transcribe(key, ACCOUNT, "@cf/openai/whisper-large-v3-turbo", &silence(), &o).await,
                ),
                _ => {}
            }
        }
        // The key is read by the app's own function and never shown.
        let key = if has_key(p) { require_key(p).unwrap() } else { "made-up-key-000000000000000000".into() };
        let saved = if has_key(p) { "SAVED KEY" } else { "made-up key" };
        let list = match p {
            SecretProvider::Openai => openai::list_models(&key).await,
            SecretProvider::Gemini => gemini::list_models(&key).await,
            SecretProvider::Anthropic => enhancement::list_claude_models(&key).await,
            SecretProvider::Chatgpt => chatgpt::list_models().await,
            SecretProvider::Groq => compat::list_groq_models(&key).await,
            SecretProvider::Openrouter => compat::list_openrouter_models(&key).await,
            SecretProvider::Huggingface => hosted::list_hf_models(&key).await,
            SecretProvider::Cloudflare => hosted::list_cf_models(&key, ACCOUNT).await,
            SecretProvider::Qwen => qwen::check_key(&key, "intl").await.map(|()| Vec::new()),
        };
        if let Ok(l) = &list {
            let n = |u: &str| l.iter().filter(|m| m.uses.contains(&u)).count();
            println!("  {} models: {} live, {} file, {} text", l.len(), n("live"), n("file"), n("text"));
            let known = super::registry::provider(id).unwrap().models;
            let gone: Vec<_> = known.iter().filter(|m| !l.iter().any(|x| x.id == m.id)).map(|m| m.id).collect();
            println!("  not listed any more: {gone:?}");
            if l.len() < 30 {
                println!("  listed: {:?}", l.iter().map(|m| m.id.as_str()).collect::<Vec<_>>());
            }
        }
        told(&format!("connection test, {saved}"), list);
    }
}
