//! Curated provider and model registry: what each provider officially supports, how it authenticates and what it
//! costs. The UI draws its cards and pickers from this data, and model discovery is checked against it, so an
//! unknown model can never become a live voice-typing choice by accident.
//!
//! Facts come from the official pages linked in each entry, read on `CHECKED`. Prices and free quotas change:
//! the UI always shows the date and the pricing link next to them.

use serde::Serialize;

pub const CHECKED: &str = "2026-12-12";

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Capability {
    /// Streaming recognition with partial results.
    LiveTranscription,
    FileTranscription,
    TextEnhancement,
    LocalOfflineTranscription,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PricingClass {
    /// No account, no key, runs on this PC.
    FreeLocal,
    /// The provider has a free tier, but a key is required.
    FreeTier,
    /// Temporary credits, not a permanent free tier.
    FreeTrial,
    /// Free `:free` models behind a key.
    FreeModelRouterKey,
    Paid,
    /// Part of an app plan the user already has.
    Plan,
    Unknown,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AuthMethod {
    None,
    ApiKey,
    /// A sign-in in the browser; no key.
    Account,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Integration {
    /// Works in this app.
    Available,
    /// Known, but this app has no adapter for it. Shown for information only. None at the moment.
    #[allow(dead_code)]
    NotIntegrated,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Streaming {
    /// Partial results while speaking.
    True,
    /// One answer per uploaded file.
    FileOnly,
    /// Text in, text out.
    Text,
}

#[derive(Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
}

#[derive(Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    /// "live" | "file" | "text"
    pub use_for: &'static str,
    pub streaming: Streaming,
    pub pricing: PricingClass,
    pub languages: Option<&'static str>,
    /// Whether the provider returns real timestamps (needed for SRT/VTT export).
    pub timestamps: bool,
    pub note: &'static str,
}

#[derive(Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub integration: Integration,
    pub auth: AuthMethod,
    pub capabilities: &'static [Capability],
    pub pricing: PricingClass,
    pub pricing_note: &'static str,
    pub checked: &'static str,
    /// What happens to the audio/text sent there.
    pub data_note: &'static str,
    pub setup: &'static str,
    pub multilingual: bool,
    /// Whether the connection test returns a model list.
    pub discovery: bool,
    /// Exactly what "Test connection" proves.
    pub test_note: &'static str,
    pub regions: &'static [Region],
    pub key_url: Option<&'static str>,
    pub docs_url: &'static str,
    pub pricing_url: Option<&'static str>,
    pub terms_url: Option<&'static str>,
    pub privacy_url: Option<&'static str>,
    pub models: &'static [Model],
}

use Capability::*;

const fn live(id: &'static str, name: &'static str, pricing: PricingClass, note: &'static str) -> Model {
    Model {
        id,
        name,
        use_for: "live",
        streaming: Streaming::True,
        pricing,
        languages: Some("Multilingual"),
        timestamps: false,
        note,
    }
}
const fn file(
    id: &'static str,
    name: &'static str,
    pricing: PricingClass,
    timestamps: bool,
    note: &'static str,
) -> Model {
    Model {
        id,
        name,
        use_for: "file",
        streaming: Streaming::FileOnly,
        pricing,
        languages: Some("Multilingual"),
        timestamps,
        note,
    }
}
const fn text(id: &'static str, name: &'static str, pricing: PricingClass, note: &'static str) -> Model {
    Model { id, name, use_for: "text", streaming: Streaming::Text, pricing, languages: None, timestamps: false, note }
}

const LIST_TEST: &str = "Checks the key by listing models. Sends no audio or text and does not prove live access.";

pub static PROVIDERS: &[Provider] = &[
    Provider {
        id: "local",
        name: "Local speech engine (Vosk)",
        summary: "Transcribes on this PC. No account, no API key, and no internet after the one-time model download.",
        integration: Integration::Available,
        auth: AuthMethod::None,
        capabilities: &[LocalOfflineTranscription, LiveTranscription, FileTranscription],
        pricing: PricingClass::FreeLocal,
        pricing_note: "Free. Uses this PC's processor, memory and disk.",
        checked: CHECKED,
        data_note: "Audio stays on this PC. Only the engine and model files are downloaded, once, when you ask for them.",
        setup: "Download one language model below.",
        multilingual: false,
        discovery: false,
        test_note: "",
        regions: &[],
        key_url: None,
        docs_url: "https://alphacephei.com/vosk/",
        pricing_url: None,
        terms_url: Some("https://github.com/alphacep/vosk-api/blob/master/COPYING"),
        privacy_url: None,
        models: &[],
    },
    Provider {
        id: "gemini",
        name: "Google Gemini",
        summary: "Live voice typing, file transcription and text enhancement.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[LiveTranscription, FileTranscription, TextEnhancement],
        pricing: PricingClass::FreeTier,
        pricing_note: "Both transcription models are listed with a free tier; paid use is billed by audio length. Check the pricing page for other models.",
        checked: CHECKED,
        data_note: "Audio is sent to Google. On the free tier Google states that content is used to improve its products; on the paid tier it states that it is not.",
        setup: "Create a key in Google AI Studio > Get API key. A Gemini app subscription is separate from API access.",
        multilingual: true,
        discovery: true,
        test_note: LIST_TEST,
        regions: &[],
        key_url: Some("https://aistudio.google.com/apikey"),
        docs_url: "https://ai.google.dev/gemini-api/docs",
        pricing_url: Some("https://ai.google.dev/gemini-api/docs/pricing"),
        terms_url: Some("https://ai.google.dev/gemini-api/terms"),
        privacy_url: Some("https://policies.google.com/privacy"),
        models: &[
            live(
                "gemini-transcribe-live-1",
                "Gemini Transcribe Live 1",
                PricingClass::FreeTier,
                "Google's current model for live transcription, and the one it recommends.",
            ),
            live(
                "gemini-3.5-transcribe-live",
                "Gemini 3.5 Transcribe Live",
                PricingClass::FreeTier,
                "The model before it. Works the same way; costs more on a paid account.",
            ),
            file(
                "gemini-transcribe-1",
                "Gemini Transcribe 1",
                PricingClass::FreeTier,
                true,
                "Made for recordings: 93 languages, speakers and the time of every word, for SRT/VTT. Its own free limit.",
            ),
            file(
                "gemini-3.6-flash",
                "Gemini 3.6 Flash",
                PricingClass::FreeTier,
                false,
                "General model that also listens. Follows spoken context well, but its free limit is small.",
            ),
            file(
                "gemini-3.5-flash-lite",
                "Gemini 3.5 Flash-Lite",
                PricingClass::FreeTier,
                false,
                "Fast, with a larger free limit. Less accurate with noise and several speakers.",
            ),
        ],
    },
    Provider {
        id: "openai",
        name: "OpenAI",
        summary: "Live voice typing, file transcription and text enhancement.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[LiveTranscription, FileTranscription, TextEnhancement],
        pricing: PricingClass::Paid,
        pricing_note: "Usage-based. ChatGPT Free, Go, Plus and Pro plans do not include API access.",
        checked: CHECKED,
        data_note: "Audio or text is sent to OpenAI and handled under its API terms.",
        setup: "Create a key at platform.openai.com > API keys. API billing is separate from ChatGPT.",
        multilingual: true,
        discovery: true,
        test_note: LIST_TEST,
        regions: &[],
        key_url: Some("https://platform.openai.com/api-keys"),
        docs_url: "https://developers.openai.com/api/docs/guides/transcription",
        pricing_url: Some("https://openai.com/api/pricing/"),
        terms_url: Some("https://openai.com/policies/"),
        privacy_url: Some("https://openai.com/policies/privacy-policy/"),
        models: &[
            live("gpt-live-transcribe", "GPT Live Transcribe", PricingClass::Paid, "Streaming transcription session."),
            file("gpt-transcribe", "GPT Transcribe", PricingClass::Paid, false, "Recommended for files. Text only."),
            file("whisper-1", "Whisper", PricingClass::Paid, true, "Returns timestamps for SRT/VTT, but is deprecated."),
        ],
    },
    Provider {
        id: "groq",
        name: "Groq",
        summary: "Fast Whisper file transcription and text enhancement. No live voice typing.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[FileTranscription, TextEnhancement],
        pricing: PricingClass::FreeTier,
        pricing_note: "Free tier with request and audio limits per hour and day; each file is counted as at least 10 seconds.",
        checked: CHECKED,
        data_note: "Audio or text is sent to Groq and handled under its terms.",
        setup: "Create a key in the Groq console > API Keys.",
        multilingual: true,
        discovery: true,
        test_note: LIST_TEST,
        regions: &[],
        key_url: Some("https://console.groq.com/keys"),
        docs_url: "https://console.groq.com/docs/speech-to-text",
        pricing_url: Some("https://console.groq.com/docs/models"),
        terms_url: Some("https://groq.com/terms-of-use"),
        privacy_url: Some("https://groq.com/privacy-policy"),
        models: &[
            file("whisper-large-v3-turbo", "Whisper Large v3 Turbo", PricingClass::FreeTier, true, "Fast. Timestamps for SRT/VTT."),
            file("whisper-large-v3", "Whisper Large v3", PricingClass::FreeTier, true, "More accurate, slower. Timestamps for SRT/VTT."),
            text("openai/gpt-oss-120b", "GPT-OSS 120B", PricingClass::FreeTier, "Writes better than the smaller one."),
            text("openai/gpt-oss-20b", "GPT-OSS 20B", PricingClass::FreeTier, "Smaller and faster."),
            text("qwen/qwen3.8-27b", "Qwen 3.8 27B", PricingClass::FreeTier, "A preview: Groq may remove it at short notice."),
        ],
    },
    Provider {
        id: "qwen",
        name: "Qwen Cloud",
        summary: "Live voice typing, file transcription and text enhancement.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[LiveTranscription, FileTranscription, TextEnhancement],
        pricing: PricingClass::FreeTrial,
        pricing_note: "A trial quota for new accounts in the Singapore region, for a limited time. Then usage-based.",
        checked: CHECKED,
        data_note: "Audio or text is sent to Alibaba Cloud in the region you select.",
        setup: "Create a key in the Qwen Cloud console and select the region it was created in. Keys do not work in other regions.",
        multilingual: true,
        discovery: false,
        test_note: "Opens an authenticated connection to the selected region and closes it. No audio is sent and models are not checked.",
        regions: &[
            Region { id: "intl", name: "Singapore", note: "" },
            Region { id: "cn", name: "China (Beijing)", note: "" },
            Region { id: "eu", name: "Germany (Frankfurt)", note: "Live: only Qwen Audio 3.0 Flash Streaming is documented here." },
            Region { id: "us", name: "US (Virginia)", note: "Live transcription is not documented for this region." },
        ],
        key_url: None,
        docs_url: "https://docs.qwencloud.com/developer-guides/speech/asr-realtime",
        pricing_url: Some("https://docs.qwencloud.com/developer-guides/speech/speech-to-text-models"),
        terms_url: None,
        privacy_url: None,
        models: &[
            live("qwen-audio-3.1-asr-flash-streaming", "Qwen Audio 3.1 Flash Streaming", PricingClass::FreeTrial, "Streaming. Singapore and Beijing."),
            live("qwen-audio-3.0-asr-flash-streaming", "Qwen Audio 3.0 Flash Streaming", PricingClass::FreeTrial, "Streaming. The model documented for Frankfurt."),
            file("qwen3-asr-flash", "Qwen3 ASR Flash", PricingClass::FreeTrial, false, "Text only. The long-file models need a public web address for the file, so this app cannot use them."),
            text("qwen3.7-plus", "Qwen 3.7 Plus", PricingClass::FreeTrial, "General text model."),
            text("qwen4-max", "Qwen 4 Max", PricingClass::FreeTrial, "Most capable."),
            text("qwen3.8-flash", "Qwen 3.8 Flash", PricingClass::FreeTrial, "Fast, lower cost."),
        ],
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        summary: "One key for many text models, including free ones. Text enhancement only in this app.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[TextEnhancement],
        pricing: PricingClass::FreeModelRouterKey,
        pricing_note: "Models ending in :free cost nothing but need a key and have daily request limits. Other models are usage-based.",
        checked: CHECKED,
        data_note: "Text is sent to OpenRouter, which passes it to the model's host. Each host has its own data policy.",
        setup: "Create a key at openrouter.ai > Keys.",
        multilingual: true,
        discovery: true,
        test_note: "Checks the key, then lists text models. Sends no transcript.",
        regions: &[],
        key_url: Some("https://openrouter.ai/settings/keys"),
        docs_url: "https://openrouter.ai/docs",
        pricing_url: Some("https://openrouter.ai/collections/free-models"),
        terms_url: Some("https://openrouter.ai/terms"),
        privacy_url: Some("https://openrouter.ai/privacy"),
        models: &[text(
            "openrouter/free",
            "Free models router",
            PricingClass::FreeModelRouterKey,
            "OpenRouter picks an available free model for each request, so quality varies.",
        )],
    },
    Provider {
        id: "chatgpt",
        name: "ChatGPT plan",
        summary: "Sign in with your ChatGPT account and use your plan to correct and translate: what you dictate, your files and recordings, and in AI Enhancement. No API key.",
        integration: Integration::Available,
        auth: AuthMethod::Account,
        capabilities: &[TextEnhancement],
        pricing: PricingClass::Plan,
        pricing_note: "Uses the limits of your own ChatGPT plan, which you share with ChatGPT itself. Voiscription charges nothing. OpenAI names the Go, Plus, Pro and Business plans.",
        checked: CHECKED,
        data_note: "Text (never audio) is sent to OpenAI where you chose it for correcting or translating. The app cannot see your ChatGPT conversations.",
        setup: "Your browser opens OpenAI's sign-in page. The app never sees your password, and the sign-in is kept in Windows Credential Manager. This is a preview by OpenAI, and OpenAI does not allow audio with it: turning speech into text needs Gemini, an offline model or an OpenAI API key. Your plan can then correct and translate that text, under \"Correct and translate with\" on the Voice Typing and Transcribe Files pages.",
        multilingual: true,
        discovery: true,
        test_note: "Checks the sign-in by listing the models of your plan. Sends no text and uses none of your limit.",
        regions: &[],
        key_url: None,
        docs_url: "https://help.openai.com/en/articles/20001542",
        pricing_url: Some("https://chatgpt.com/settings/usage"),
        terms_url: Some("https://openai.com/policies/terms-of-use"),
        privacy_url: Some("https://openai.com/policies/privacy-policy"),
        models: &[],
    },
    Provider {
        id: "anthropic",
        name: "Anthropic Claude",
        summary: "Corrects and translates what you dictate, your files and recordings, and works in AI Enhancement. Claude does not take audio.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[TextEnhancement],
        pricing: PricingClass::Paid,
        pricing_note: "Usage-based. Claude app plans are billed separately from the API.",
        checked: CHECKED,
        data_note: "Text (never audio) is sent to Anthropic where you chose it for correcting or translating.",
        setup: "Create a key in the Claude Console > API keys. A sign-in with a Claude Pro or Max plan is not possible: Anthropic does not permit other apps to offer it. After Test connection, the app lists the models your key can use.",
        multilingual: true,
        discovery: true,
        test_note: LIST_TEST,
        regions: &[],
        key_url: Some("https://platform.claude.com/settings/keys"),
        docs_url: "https://platform.claude.com/docs/en/build-with-claude/working-with-messages",
        pricing_url: Some("https://claude.com/pricing"),
        terms_url: Some("https://www.anthropic.com/legal/commercial-terms"),
        privacy_url: Some("https://www.anthropic.com/legal/privacy"),
        models: &[
            text("claude-opus-5-5", "Claude Opus 5.5", PricingClass::Paid, "Default."),
            text("claude-sonnet-5-5", "Claude Sonnet 5.5", PricingClass::Paid, "Faster, lower cost."),
            text("claude-haiku-5-5", "Claude Haiku 5.5", PricingClass::Paid, "Fastest, lowest cost."),
        ],
    },
    Provider {
        id: "huggingface",
        name: "Hugging Face",
        summary: "One token for open speech and text models on many hosts. Files and text; no live voice typing.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[FileTranscription, TextEnhancement],
        pricing: PricingClass::Paid,
        pricing_note: "Usage-based, at the price of the host that answers. A free account has no credit included; a PRO account has a small monthly credit, and more can be bought.",
        checked: "2026-12-13",
        data_note: "Audio or text is sent to Hugging Face, which passes it to the host of the model. Each host has its own data policy.",
        setup: "Create a fine-grained token with the permission \"Make calls to Inference Providers\". \"Get a key\" opens that page with the permission already chosen.",
        multilingual: true,
        discovery: true,
        test_note: "Checks the token, then lists speech and text models. Sends no audio or text and does not prove that your account has credit.",
        regions: &[],
        key_url: Some(
            "https://huggingface.co/settings/tokens/new?ownUserPermissions=inference.serverless.write&tokenType=fineGrained",
        ),
        docs_url: "https://huggingface.co/docs/inference-providers/guides/speech-to-text",
        pricing_url: Some("https://huggingface.co/docs/inference-providers/en/pricing"),
        terms_url: Some("https://huggingface.co/terms-of-service"),
        privacy_url: Some("https://huggingface.co/privacy"),
        models: &[
            file(
                "openai/whisper-large-v3",
                "Whisper Large v3",
                PricingClass::Paid,
                true,
                "Accurate, about 100 languages. Timestamps for SRT/VTT if the host returns them.",
            ),
            file(
                "openai/whisper-large-v3-turbo",
                "Whisper Large v3 Turbo",
                PricingClass::Paid,
                true,
                "Faster, a little less accurate. Timestamps if the host returns them.",
            ),
            text("deepseek-ai/DeepSeek-V4.1-Flash", "DeepSeek V4.1 Flash", PricingClass::Paid, "Fast general model."),
            text("openai/gpt-oss-120b", "GPT-OSS 120B", PricingClass::Paid, "Open-weight model."),
            text("google/gemma-4-31B-it", "Gemma 4 31B", PricingClass::Paid, "Good with many languages."),
        ],
    },
    Provider {
        id: "cloudflare",
        name: "Cloudflare Workers AI",
        summary: "Whisper for files and open text models, with a free amount every day. No live voice typing.",
        integration: Integration::Available,
        auth: AuthMethod::ApiKey,
        capabilities: &[FileTranscription, TextEnhancement],
        pricing: PricingClass::FreeTier,
        pricing_note: "10,000 units (\"neurons\") a day are free, also without a paid plan. That is about 3.5 hours of audio with Whisper Large v3 Turbo, less if you also correct text. It starts again at 00:00 UTC.",
        checked: "2026-12-13",
        data_note: "Audio or text is sent to Cloudflare and handled under its terms.",
        setup: "You need two things from the Cloudflare dashboard, under Workers AI > Use REST API: your account ID, and an API token made with the Workers AI template.",
        multilingual: true,
        discovery: true,
        test_note: "Checks the token and the account ID by listing models. Sends no audio or text.",
        regions: &[],
        key_url: Some("https://dash.cloudflare.com/?to=/:account/ai/workers-ai"),
        docs_url: "https://developers.cloudflare.com/workers-ai/get-started/rest-api/",
        pricing_url: Some("https://developers.cloudflare.com/workers-ai/platform/pricing/"),
        terms_url: Some("https://www.cloudflare.com/terms/"),
        privacy_url: Some("https://www.cloudflare.com/privacypolicy/"),
        models: &[
            file(
                "@cf/openai/whisper-large-v3-turbo",
                "Whisper Large v3 Turbo",
                PricingClass::FreeTier,
                true,
                "About 100 languages. Timestamps for SRT/VTT.",
            ),
            text("@cf/zai-org/glm-4.7-flash", "GLM 4.7 Flash", PricingClass::FreeTier, "Fast, many languages."),
            text("@cf/google/gemma-4-26b-a4b-it", "Gemma 4 26B", PricingClass::FreeTier, "Good with many languages."),
            text("@cf/openai/gpt-oss-20b", "GPT-OSS 20B", PricingClass::FreeTier, "Open-weight model."),
            text(
                "@cf/mistralai/mistral-small-3.1-24b-instruct",
                "Mistral Small 3.1",
                PricingClass::FreeTier,
                "General text model.",
            ),
        ],
    },
];

impl Provider {
    /// Official page for "key", "docs", "pricing", "terms" or "privacy".
    pub fn link(&self, kind: &str) -> Option<&'static str> {
        match kind {
            "key" => self.key_url,
            "docs" => Some(self.docs_url),
            "pricing" => self.pricing_url,
            "terms" => self.terms_url,
            "privacy" => self.privacy_url,
            _ => None,
        }
    }
}

pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// Whether the registry lists this model for this use ("live", "file" or "text").
pub fn is_known(provider_id: &str, model: &str, use_for: &str) -> bool {
    provider(provider_id).is_some_and(|p| p.models.iter().any(|m| m.id == model && m.use_for == use_for))
}

/// Whether the app can use this provider for "live", "file" or "text".
pub fn supports(provider_id: &str, use_for: &str) -> bool {
    let cap = match use_for {
        "live" => LiveTranscription,
        "file" => FileTranscription,
        _ => TextEnhancement,
    };
    provider(provider_id).is_some_and(|p| p.integration == Integration::Available && p.capabilities.contains(&cap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::SecretProvider;

    #[test]
    fn registry_is_consistent() {
        for p in PROVIDERS {
            let urls = [p.key_url, Some(p.docs_url), p.pricing_url, p.terms_url, p.privacy_url];
            assert!(urls.iter().flatten().all(|u| u.starts_with("https://")), "{}", p.id);
            for m in p.models {
                assert!(supports(p.id, m.use_for), "{}: {} claims an unsupported use", p.id, m.id);
                assert_eq!(m.use_for == "live", m.streaming == Streaming::True, "{}", m.id);
            }
            // Every connectable cloud provider has a credential slot, and only those.
            let needs_key = p.integration == Integration::Available && p.auth != AuthMethod::None;
            assert_eq!(needs_key, SecretProvider::parse(p.id).is_ok(), "{}", p.id);
        }
        assert_eq!(SecretProvider::all().len(), 9);
    }

    #[test]
    fn links_come_only_from_the_registry() {
        let p = provider("gemini").unwrap();
        assert_eq!(p.link("docs"), Some(p.docs_url));
        assert_eq!(p.link("https://example.com"), None);
        assert_eq!(provider("local").unwrap().link("key"), None);
    }

    #[test]
    fn capabilities_are_not_overstated() {
        assert!(supports("local", "live") && supports("local", "file") && !supports("local", "text"));
        assert!(!supports("anthropic", "live") && !supports("anthropic", "file"));
        assert!(supports("chatgpt", "text") && !supports("chatgpt", "live") && !supports("chatgpt", "file"));
        assert!(!supports("groq", "live") && !supports("openrouter", "file"));
        for id in ["huggingface", "cloudflare"] {
            assert!(supports(id, "file") && supports(id, "text") && !supports(id, "live"), "{id}");
            let s = crate::storage::settings::AppSettings::default();
            assert!(["file", "text"].iter().all(|u| is_known(id, s.ai.model_for(id, u), u)), "{id}: the usual models");
        }
        assert!(!supports("nobody", "file"), "an unknown provider is never selectable");
        assert!(is_known("gemini", "gemini-transcribe-live-1", "live"));
        assert!(!is_known("gemini", "gemini-transcribe-live-1", "file"));
        for model in crate::transcription::gemini::file_models("") {
            assert!(is_known("gemini", model, "file"), "{model}");
        }
        assert!(!is_known("openai", "gpt-realtime", "live"));
    }

    #[test]
    fn only_the_local_engine_is_called_free_without_a_key() {
        for p in PROVIDERS {
            assert_eq!(p.pricing == PricingClass::FreeLocal, p.auth == AuthMethod::None, "{}", p.id);
        }
    }
}
