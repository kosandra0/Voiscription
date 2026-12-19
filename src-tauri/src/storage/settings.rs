//! Non-secret preferences. Stored as one JSON document in `app_settings` under `settings.v1`.
//! API keys are NOT part of this struct; they live in Windows Credential Manager.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::db::{now_iso, Db};
use crate::error::{AppError, AppResult};

pub const SETTINGS_KEY: &str = "settings.v1";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub appearance: AppearanceSettings,
    pub audio: AudioSettings,
    pub voice: VoiceSettings,
    pub recording: RecordingSettings,
    pub ai: AiSettings,
    pub performance: PerformanceSettings,
    pub media: MediaSettings,
    pub general: GeneralSettings,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceSettings {
    /// One of `THEMES`, or "system" (dark or light, as in Windows)
    pub theme: String,
    /// "slate" | "sage" | "amber" | "rose" | "violet"
    pub accent: String,
    /// 0 to 24 px. A damaged stored value is corrected instead of resetting every setting.
    #[serde(deserialize_with = "lenient_radius")]
    pub corner_radius: u8,
    /// Corners of the app window itself, 0 to 24 px.
    #[serde(deserialize_with = "lenient_radius")]
    pub window_radius: u8,
    /// Buttons of the window: "windows" | "traffic" | "pill" | "minimal" | "system" (the title bar of Windows)
    pub title_bar: String,
    /// The sidebar shows only its icons.
    pub sidebar_collapsed: bool,
    /// "comfortable" | "compact"
    pub density: String,
    pub animations: bool,
    /// "slow" | "normal" | "fast"
    pub animation_speed: String,
    pub font_scale: f32,
    /// One of `FONTS`: the typeface of the whole app.
    pub font_family: String,
    pub translucent: bool,
}

const DEFAULT_RADIUS: u8 = 10;

/// Typefaces that come with Windows, so nothing has to be downloaded. The screen maps each to a font stack.
pub const FONTS: &[&str] = &[
    "segoe",
    "times",
    "georgia",
    "cambria",
    "palatino",
    "constantia",
    "calibri",
    "candara",
    "corbel",
    "verdana",
    "trebuchet",
];

pub const THEMES: &[&str] = &[
    "plum", "dark", "light", "system", "lagoon", "dusk", "forest", "rosewood", "ember", "mist", "blossom", "aurora",
    "nebula", "ocean", "graphite", "mint", "lavender",
];
pub const TITLE_BARS: &[&str] = &["windows", "traffic", "pill", "minimal", "system"];

fn lenient_radius<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_f64().map(|r| r.round().clamp(0.0, 24.0) as u8).unwrap_or(DEFAULT_RADIUS))
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        AppearanceSettings {
            theme: "plum".into(),
            accent: "theme".into(),
            corner_radius: DEFAULT_RADIUS,
            window_radius: DEFAULT_RADIUS,
            title_bar: "windows".into(),
            sidebar_collapsed: false,
            density: "comfortable".into(),
            animations: true,
            animation_speed: "normal".into(),
            font_scale: 1.0,
            font_family: "segoe".into(),
            translucent: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioSettings {
    /// Stable CPAL device id; `None` = system default.
    pub input_device_id: Option<String>,
    pub auto_fallback: bool,
    /// "mix" | "left" | "right": which side of a stereo microphone is used.
    pub channel: String,
    /// "off" | "noise" | "voice": noise cancellation for voice typing.
    pub noise: String,
}

impl AudioSettings {
    /// The only channel to use, or none for all of them mixed.
    pub fn side(&self) -> Option<usize> {
        match self.channel.as_str() {
            "left" => Some(0),
            "right" => Some(1),
            _ => None,
        }
    }
}

impl Default for AudioSettings {
    fn default() -> Self {
        AudioSettings { input_device_id: None, auto_fallback: true, channel: "mix".into(), noise: "off".into() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutSettings {
    pub toggle: String,
    pub push_to_talk: String,
    pub widget: String,
    /// Ends the running session at once; registered only while one runs. The only one that may be a single key.
    pub cancel: String,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        ShortcutSettings {
            toggle: "Ctrl+Shift+Space".into(),
            push_to_talk: "Ctrl+Alt+Space".into(),
            widget: "Ctrl+Shift+V".into(),
            cancel: "Escape".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    pub shortcuts: ShortcutSettings,
    pub push_to_talk_enabled: bool,
    /// "live" | "onStop" | "preview"
    pub insertion_mode: String,
    /// Expected languages as BCP-47 / ISO-639-1 codes, e.g. "en" or "hi-IN, en-IN". Empty = automatic.
    pub language: String,
    pub vocabulary: Vec<String>,
    pub sounds: bool,
    pub widget_enabled: bool,
    /// What to do when the foreground window changed since dictation started:
    /// "current" = insert into whatever is focused now; "original" = only insert into the original
    /// window, otherwise keep text in the app and offer copy.
    pub target_policy: String,
    /// Copy the text to the clipboard when native insertion fails (explicit opt-in).
    pub clipboard_fallback: bool,
    /// Save each dictation session to the Library.
    pub save_history: bool,
    /// Punctuation, quotation marks and small grammar fixes by the live provider's text model, phrase by phrase.
    pub smart_format: bool,
    /// How much smart formatting may change: "light" (punctuation, small slips) | "full" (whole sentences in correct
    /// grammar, misheard words).
    pub correction: String,
    /// Language the spoken words are translated into before they are typed; "" = not translated.
    pub translate_to: String,
    /// "native" | "latin" (every language in English letters)
    pub script: String,
    /// The provider whose text model corrects and translates; "" = the one that transcribes. It gets text, never sound.
    pub writer: String,
    /// Voice typing stops by itself after this many minutes without words; 0 = never.
    pub idle_stop_minutes: u8,
    /// Let the text model hear each phrase again (Gemini only): better words in every language, accents and feeling.
    pub listen_again: bool,
    /// Correct with the chosen text model first instead of the provider's quick one (Gemini only).
    pub careful: bool,
    /// Learn misheard words, names and languages from the user's own text (kept on this PC).
    pub learn: bool,
    /// Cancelling types the words recognised so far; off = they are thrown away.
    pub cancel_types: bool,
    /// Size of the floating widget in percent.
    #[serde(deserialize_with = "lenient_widget")]
    pub widget_size: u8,
    /// One line only: no recognised text in the widget.
    pub widget_compact: bool,
}

pub const WIDGET_SIZES: std::ops::RangeInclusive<u8> = 60..=130;
const DEFAULT_WIDGET_SIZE: u8 = 85;

fn lenient_widget<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    let (least, most) = (f64::from(*WIDGET_SIZES.start()), f64::from(*WIDGET_SIZES.end()));
    Ok(v.as_f64().map(|r| r.round().clamp(least, most) as u8).unwrap_or(DEFAULT_WIDGET_SIZE))
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings {
            shortcuts: ShortcutSettings::default(),
            push_to_talk_enabled: true,
            insertion_mode: "live".into(),
            language: String::new(),
            vocabulary: Vec::new(),
            sounds: true,
            widget_enabled: true,
            target_policy: "current".into(),
            clipboard_fallback: true,
            save_history: true,
            smart_format: true,
            correction: "full".into(),
            translate_to: String::new(),
            script: "native".into(),
            writer: String::new(),
            idle_stop_minutes: 2,
            listen_again: true,
            careful: false,
            learn: true,
            cancel_types: true,
            widget_size: DEFAULT_WIDGET_SIZE,
            widget_compact: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RecordingSettings {
    /// Custom recordings folder; `None` = app data folder.
    pub folder: Option<String>,
    pub auto_title: bool,
    pub confirm_delete: bool,
}

impl Default for RecordingSettings {
    fn default() -> Self {
        RecordingSettings { folder: None, auto_title: true, confirm_delete: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelSettings {
    pub openai_live: String,
    pub openai_file: String,
    pub openai_text: String,
    pub gemini_live: String,
    pub gemini_file: String,
    pub gemini_text: String,
    pub claude_text: String,
    /// Chosen from the plan's own list at the first sign-in.
    pub chatgpt_text: String,
    pub qwen_live: String,
    pub qwen_file: String,
    pub qwen_text: String,
    pub groq_file: String,
    pub groq_text: String,
    pub openrouter_text: String,
    pub huggingface_file: String,
    pub huggingface_text: String,
    pub cloudflare_file: String,
    pub cloudflare_text: String,
}

/// Takes audio and text, and has a free tier (Google's model and pricing pages, 2026-12-12).
const GEMINI_GENERAL: &str = "gemini-3.6-flash";
/// Made for transcribing files; its free tier allows 300 requests a day (same pages).
const GEMINI_FILE: &str = crate::transcription::gemini::TRANSCRIBER;

/// The model Groq names as the successor of the Llama models (console.groq.com/docs/deprecations, 2026-12-13).
const GROQ_TEXT: &str = "openai/gpt-oss-120b";

impl Default for ModelSettings {
    fn default() -> Self {
        ModelSettings {
            // Current documented IDs (OpenAI transcription guides, Gemini Live transcription guide).
            openai_live: "gpt-live-transcribe".into(),
            openai_file: "gpt-transcribe".into(),
            // No safe universal default: the user picks from the list the provider returns.
            openai_text: String::new(),
            gemini_live: "gemini-transcribe-live-1".into(),
            gemini_file: GEMINI_FILE.into(),
            gemini_text: GEMINI_GENERAL.into(),
            claude_text: "claude-opus-5-5".into(),
            chatgpt_text: String::new(),
            qwen_live: "qwen-audio-3.1-asr-flash-streaming".into(),
            qwen_file: "qwen3-asr-flash".into(),
            qwen_text: "qwen3.7-plus".into(),
            groq_file: "whisper-large-v3-turbo".into(),
            groq_text: GROQ_TEXT.into(),
            openrouter_text: "openrouter/free".into(),
            huggingface_file: "openai/whisper-large-v3".into(),
            huggingface_text: "deepseek-ai/DeepSeek-V4.1-Flash".into(),
            cloudflare_file: "@cf/openai/whisper-large-v3-turbo".into(),
            cloudflare_text: "@cf/zai-org/glm-4.7-flash".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiSettings {
    /// A provider id from the registry that supports the use, "local", or "" (not chosen).
    pub live_provider: String,
    pub file_provider: String,
    pub enhance_provider: String,
    pub models: ModelSettings,
    pub enhancement_enabled: bool,
    /// OpenAI live transcription latency/accuracy trade-off: minimal|low|medium|high|xhigh.
    pub openai_live_delay: String,
    /// Region the Qwen key belongs to: intl|cn|eu|us.
    pub qwen_region: String,
    /// Cloudflare's address contains the account. Not a secret: it opens nothing without the token.
    pub cloudflare_account: String,
    /// Selected on-device model, "" until one is downloaded.
    pub local_model: String,
    pub delete_temp_audio: bool,
}

impl Default for AiSettings {
    fn default() -> Self {
        AiSettings {
            live_provider: String::new(),
            file_provider: String::new(),
            enhance_provider: String::new(),
            models: ModelSettings::default(),
            enhancement_enabled: true,
            openai_live_delay: "low".into(),
            qwen_region: "intl".into(),
            cloudflare_account: String::new(),
            local_model: String::new(),
            delete_temp_audio: true,
        }
    }
}

impl AiSettings {
    /// After a speech model was downloaded: use it for voice typing and files where nothing is chosen yet.
    pub fn fill_unset_with_local(&mut self) {
        for p in [&mut self.live_provider, &mut self.file_provider] {
            if p.is_empty() {
                *p = "local".into();
            }
        }
    }

    /// What a provider needs besides its key: the region of Qwen or the account of Cloudflare.
    pub fn place(&self, provider: &str) -> &str {
        match provider {
            "cloudflare" => &self.cloudflare_account,
            _ => &self.qwen_region,
        }
    }

    /// The selected model of a provider for "live", "file" or "text"; "" when there is none.
    pub fn model_for(&self, provider: &str, use_for: &str) -> &str {
        let m = &self.models;
        match (provider, use_for) {
            ("local", "live" | "file") => &self.local_model,
            ("openai", "live") => &m.openai_live,
            ("openai", "file") => &m.openai_file,
            ("openai", "text") => &m.openai_text,
            ("gemini", "live") => &m.gemini_live,
            ("gemini", "file") => &m.gemini_file,
            ("gemini", "text") => &m.gemini_text,
            ("anthropic", "text") => &m.claude_text,
            ("chatgpt", "text") => &m.chatgpt_text,
            ("qwen", "live") => &m.qwen_live,
            ("qwen", "file") => &m.qwen_file,
            ("qwen", "text") => &m.qwen_text,
            ("groq", "file") => &m.groq_file,
            ("groq", "text") => &m.groq_text,
            ("openrouter", "text") => &m.openrouter_text,
            ("huggingface", "file") => &m.huggingface_file,
            ("huggingface", "text") => &m.huggingface_text,
            ("cloudflare", "file") => &m.cloudflare_file,
            ("cloudflare", "text") => &m.cloudflare_text,
            _ => "",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PerformanceSettings {
    /// "auto" | "on" | "off"
    pub low_resource: String,
    pub max_concurrent_jobs: u8,
    pub ffmpeg_threads: u8,
    pub pause_when_hidden: bool,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        PerformanceSettings {
            low_resource: "auto".into(),
            max_concurrent_jobs: 1,
            ffmpeg_threads: 1,
            pause_when_hidden: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaSettings {
    /// Folder containing ffmpeg.exe and ffprobe.exe; `None` = auto-detect.
    pub ffmpeg_dir: Option<String>,
    /// For file and recording transcripts, as in `VoiceSettings`.
    pub translate_to: String,
    pub script: String,
    pub writer: String,
    /// Correct grammar and misheard words of the finished transcript. The original is kept.
    pub correct: bool,
    /// Tell the voices apart and begin each turn with "Speaker 1:", where the provider can.
    pub speakers: bool,
}

impl Default for MediaSettings {
    fn default() -> Self {
        MediaSettings {
            ffmpeg_dir: None,
            translate_to: String::new(),
            script: "native".into(),
            writer: String::new(),
            correct: false,
            speakers: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralSettings {
    pub close_to_tray: bool,
    pub onboarding_done: bool,
    /// Start as administrator (Windows asks each time), so that text can be typed into administrator windows.
    pub run_as_admin: bool,
    /// Count words, time, languages and apps for the Statistics page (numbers only, on this PC).
    pub statistics: bool,
    /// Install a new version by itself when the app starts; off = only remind.
    pub auto_update: bool,
    /// Start with Windows (to the tray, without opening the window).
    pub start_with_windows: bool,
    /// The name the user chose on the welcome pages; shown in the greeting. Empty = none.
    pub profile_name: String,
    /// The profile picture the user chose from a file on this PC, already shrunk by the interface and stored as a
    /// `data:image/...;base64,` address. Empty = none. Never leaves this PC except through the user's own sync.
    pub profile_picture: String,
}

/// The largest profile picture address that is kept (characters). The interface shrinks pictures to about 30 KB.
/// Small enough to travel with the other settings (the account allows 100,000 characters for all of them).
const PROFILE_PICTURE_MAX: usize = 60_000;

impl Default for GeneralSettings {
    fn default() -> Self {
        GeneralSettings {
            close_to_tray: true,
            onboarding_done: false,
            run_as_admin: false,
            statistics: true,
            auto_update: false,
            start_with_windows: false,
            profile_name: String::new(),
            profile_picture: String::new(),
        }
    }
}

fn one_of(value: &mut String, allowed: &[&str], fallback: &str) {
    if !allowed.contains(&value.as_str()) {
        *value = fallback.to_string();
    }
}

impl AppSettings {
    /// Clamps and normalises every field. Run on load and on save (Rust-side validation).
    pub fn sanitized(mut self) -> Self {
        // Earlier versions offered agent models here; they refuse every request of this app.
        let m = &mut self.ai.models;
        for (m, usual) in [(&mut m.gemini_file, GEMINI_FILE), (&mut m.gemini_text, GEMINI_GENERAL)] {
            if m.trim().is_empty() || crate::transcription::gemini::unsuitable(m) {
                *m = usual.into();
            }
        }
        // Groq switched these off on 2026-08-16.
        if ["llama-3.3-70b-versatile", "llama-3.1-8b-instant"].contains(&m.groq_text.trim()) {
            m.groq_text = GROQ_TEXT.into();
        }
        // The name from the welcome pages: one line, no control characters, at most 40 characters.
        self.general.profile_name = self
            .general
            .profile_name
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .chars()
            .take(40)
            .collect();
        // The profile picture: only a small png/jpeg/webp picture address; anything else is dropped.
        let pic = self.general.profile_picture.trim();
        let ok = pic.len() <= PROFILE_PICTURE_MAX
            && ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,"].iter().any(|p| {
                pic.strip_prefix(p).is_some_and(|rest| {
                    !rest.is_empty()
                        && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
                })
            });
        self.general.profile_picture = if ok { pic.to_string() } else { String::new() };
        let a = &mut self.appearance;
        one_of(&mut a.theme, THEMES, "plum");
        one_of(&mut a.title_bar, TITLE_BARS, "windows");
        a.window_radius = a.window_radius.min(24);
        one_of(&mut a.accent, &["theme", "slate", "sage", "amber", "rose", "violet"], "violet");
        a.corner_radius = a.corner_radius.min(24);
        one_of(&mut a.density, &["comfortable", "compact"], "comfortable");
        one_of(&mut a.animation_speed, &["slow", "normal", "fast"], "normal");
        if !a.font_scale.is_finite() {
            a.font_scale = 1.0;
        }
        a.font_scale = a.font_scale.clamp(0.85, 1.3);
        one_of(&mut a.font_family, FONTS, "segoe");

        one_of(&mut self.audio.channel, &["mix", "left", "right"], "mix");
        one_of(&mut self.audio.noise, &["off", "noise", "voice"], "off");
        let v = &mut self.voice;
        one_of(&mut v.insertion_mode, &["live", "onStop", "preview"], "live");
        one_of(&mut v.target_policy, &["current", "original"], "current");
        one_of(&mut v.correction, &["light", "full"], "full");
        v.idle_stop_minutes = v.idle_stop_minutes.min(60);
        v.widget_size = v.widget_size.clamp(*WIDGET_SIZES.start(), *WIDGET_SIZES.end());
        for (target, script) in
            [(&mut v.translate_to, &mut v.script), (&mut self.media.translate_to, &mut self.media.script)]
        {
            if crate::language::target(target).is_none() {
                target.clear();
            }
            one_of(script, &["native", "latin"], "native");
        }
        for writer in [&mut v.writer, &mut self.media.writer] {
            if !crate::transcription::registry::supports(writer, "text") {
                writer.clear();
            }
        }
        v.language = crate::transcription::types::split_languages(&v.language).join(", ");
        v.vocabulary = v
            .vocabulary
            .iter()
            .map(|w| w.replace(['\r', '\n', '<', '>'], " ").trim().to_string())
            .filter(|w| !w.is_empty())
            .map(|w| w.chars().take(80).collect())
            .take(200)
            .collect();

        let ai = &mut self.ai;
        for (value, use_for) in
            [(&mut ai.live_provider, "live"), (&mut ai.file_provider, "file"), (&mut ai.enhance_provider, "text")]
        {
            if !crate::transcription::registry::supports(value, use_for) {
                value.clear();
            }
        }
        one_of(&mut ai.qwen_region, &["intl", "cn", "eu", "us"], "intl");
        ai.cloudflare_account = crate::transcription::hosted::account_id(&ai.cloudflare_account);
        if crate::transcription::local::model(&ai.local_model).is_err() {
            ai.local_model.clear();
        }
        one_of(&mut ai.openai_live_delay, &["minimal", "low", "medium", "high", "xhigh"], "low");
        for m in [
            &mut ai.models.openai_live,
            &mut ai.models.openai_file,
            &mut ai.models.openai_text,
            &mut ai.models.gemini_live,
            &mut ai.models.gemini_file,
            &mut ai.models.gemini_text,
            &mut ai.models.claude_text,
            &mut ai.models.chatgpt_text,
        ] {
            *m = sanitize_model_id(m);
        }
        for m in [
            &mut ai.models.qwen_live,
            &mut ai.models.qwen_file,
            &mut ai.models.qwen_text,
            &mut ai.models.groq_file,
            &mut ai.models.groq_text,
            &mut ai.models.openrouter_text,
            &mut ai.models.huggingface_file,
            &mut ai.models.huggingface_text,
            &mut ai.models.cloudflare_file,
            &mut ai.models.cloudflare_text,
        ] {
            *m = sanitize_body_model_id(m);
        }

        let p = &mut self.performance;
        one_of(&mut p.low_resource, &["auto", "on", "off"], "auto");
        p.max_concurrent_jobs = p.max_concurrent_jobs.clamp(1, 2);
        p.ffmpeg_threads = p.ffmpeg_threads.clamp(1, 4);
        self
    }
}

/// Model IDs end up in URLs: allow only a conservative character set.
pub fn sanitize_model_id(id: &str) -> String {
    let trimmed = id.trim().trim_start_matches("models/");
    trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@'))
        .take(100)
        .collect()
}

/// For providers that take the model only inside the JSON or form body, where IDs such as `openai/gpt-oss-20b` are valid.
pub fn sanitize_body_model_id(id: &str) -> String {
    id.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@' | '/' | '~'))
        .take(120)
        .collect()
}

pub fn load(db: &Db) -> AppResult<AppSettings> {
    let conn = db.conn()?;
    let json: Option<String> = conn
        .query_row("SELECT value_json FROM app_settings WHERE key = ?1", params![SETTINGS_KEY], |r| r.get(0))
        .optional()?;
    Ok(match json {
        Some(j) => serde_json::from_str::<AppSettings>(&j).unwrap_or_default().sanitized(),
        None => AppSettings::default(),
    })
}

pub fn save(db: &Db, settings: &AppSettings) -> AppResult<()> {
    let json = serde_json::to_string(settings).map_err(|e| AppError::Internal(e.to_string()))?;
    let conn = db.conn()?;
    conn.execute(
        "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![SETTINGS_KEY, json, now_iso()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(load(&db).unwrap(), AppSettings::default());
        let mut s = AppSettings::default();
        s.appearance.corner_radius = 20;
        s.voice.insertion_mode = "preview".into();
        save(&db, &s).unwrap();
        assert_eq!(load(&db).unwrap(), s);
    }

    #[test]
    fn sanitize_clamps_values() {
        let mut s = AppSettings::default();
        s.appearance.corner_radius = 99;
        s.appearance.theme = "neon".into();
        s.appearance.font_scale = 9.0;
        s.appearance.font_family = "comic".into();
        s.performance.max_concurrent_jobs = 0;
        s.voice.vocabulary = vec!["  ok ".into(), "".into(), "a\nb".into()];
        s.ai.models.gemini_file = "models/gemini x/../?".into();
        s.voice.translate_to = "klingon".into();
        s.media.translate_to = "zh-Hans".into();
        s.voice.script = "runes".into();
        s.voice.idle_stop_minutes = 200;
        s.audio.channel = "middle".into();
        s.audio.noise = "loud".into();
        let s = s.sanitized();
        assert_eq!((s.audio.channel.as_str(), s.audio.side()), ("mix", None));
        assert_eq!(s.audio.noise, "off");
        assert_eq!(s.appearance.corner_radius, 24);
        assert_eq!(s.appearance.theme, "plum");
        assert_eq!(s.appearance.font_scale, 1.3);
        assert_eq!(s.appearance.font_family, "segoe");
        assert_eq!(s.performance.max_concurrent_jobs, 1);
        assert_eq!(s.voice.vocabulary, vec!["ok".to_string(), "a b".to_string()]);
        assert_eq!(s.ai.models.gemini_file, "geminix..");
        assert_eq!((s.voice.translate_to.as_str(), s.voice.script.as_str()), ("", "native"));
        assert_eq!((s.media.translate_to.as_str(), s.voice.idle_stop_minutes), ("zh-Hans", 60));
    }

    #[test]
    fn corner_radius_survives_bad_stored_values() {
        let load = |v: &str| {
            let j = format!(r#"{{"appearance":{{"theme":"light","cornerRadius":{v}}}}}"#);
            serde_json::from_str::<AppSettings>(&j).unwrap().sanitized().appearance
        };
        for (stored, want) in [
            ("0", 0),
            ("1", 1),
            ("12", 12),
            ("23", 23),
            ("24", 24),
            ("25", 24),
            ("-3", 0),
            ("9999", 24),
            ("12.4", 12),
            ("\"x\"", 10),
            ("null", 10),
        ] {
            let a = load(stored);
            assert_eq!(a.corner_radius, want, "stored {stored}");
            assert_eq!(a.theme, "light", "the other settings are kept");
        }
    }

    #[test]
    fn providers_are_limited_to_what_they_support() {
        let mut s = AppSettings::default();
        s.ai.live_provider = "groq".into();
        s.ai.file_provider = "groq".into();
        s.ai.enhance_provider = "local".into();
        s.voice.writer = "chatgpt".into();
        s.media.writer = "local".into();
        s.ai.local_model = "../evil".into();
        s.ai.qwen_region = "mars".into();
        s.ai.cloudflare_account = "../../user".into();
        s.ai.models.groq_text = " openai/gpt-oss-20b\n".into();
        let s = s.sanitized();
        assert_eq!(s.ai.live_provider, "", "Groq has no live transcription");
        assert_eq!(s.ai.file_provider, "groq");
        assert_eq!(s.ai.enhance_provider, "");
        assert_eq!(
            (s.voice.writer.as_str(), s.media.writer.as_str()),
            ("chatgpt", ""),
            "only providers with text models"
        );
        assert_eq!((s.ai.local_model.as_str(), s.ai.qwen_region.as_str()), ("", "intl"));
        assert_eq!(s.ai.model_for("groq", "text"), "openai/gpt-oss-20b");
        assert_eq!(s.ai.model_for("groq", "live"), "");
        assert_eq!((s.ai.place("cloudflare"), s.ai.place("qwen")), ("", "intl"));
        let mut s = AppSettings::default();
        s.ai.models.groq_text = "llama-3.3-70b-versatile".into();
        assert_eq!(s.sanitized().ai.models.groq_text, GROQ_TEXT, "the old model no longer answers");
    }

    #[test]
    fn agent_models_chosen_in_earlier_versions_are_replaced() {
        let mut s = AppSettings::default();
        s.ai.models.gemini_text = "antigravity-preview-09-2026".into();
        s.ai.models.gemini_file = "gemini-3.8-flash".into();
        s.voice.language = " hi-IN , en-IN ".into();
        let s = s.sanitized();
        assert_eq!(s.ai.models.gemini_text, GEMINI_GENERAL);
        assert_eq!(s.ai.models.gemini_file, "gemini-3.8-flash", "a usable choice stays");
        assert_eq!(s.voice.language, "hi-IN, en-IN");
        // Settings saved before these options existed.
        let old: AppSettings =
            serde_json::from_str(r#"{"voice":{"saveHistory":true},"general":{"closeToTray":true}}"#).unwrap();
        assert!(old.voice.smart_format && !old.general.run_as_admin);
    }

    #[test]
    fn a_downloaded_model_never_replaces_a_chosen_provider() {
        let mut ai = AiSettings { live_provider: "gemini".into(), ..Default::default() };
        ai.fill_unset_with_local();
        assert_eq!((ai.live_provider.as_str(), ai.file_provider.as_str()), ("gemini", "local"));
        assert_eq!(ai.enhance_provider, "", "offline models cannot edit text");
    }

    #[test]
    fn partial_json_uses_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"appearance":{"theme":"light"}}"#).unwrap();
        assert_eq!(s.appearance.theme, "light");
        assert_eq!(s.appearance.corner_radius, 10);
        assert_eq!(s.voice.shortcuts.toggle, "Ctrl+Shift+Space");
    }

    #[test]
    fn window_and_theme_settings_are_checked() {
        let mut s = AppSettings::default();
        s.appearance.window_radius = 99;
        s.appearance.title_bar = "x".into();
        s.appearance.theme = "lagoon".into();
        s.appearance.accent = "theme".into();
        let s = s.sanitized();
        assert_eq!((s.appearance.window_radius, s.appearance.title_bar.as_str()), (24, "windows"));
        assert_eq!((s.appearance.theme.as_str(), s.appearance.accent.as_str()), ("lagoon", "theme"));
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn the_chosen_name_is_one_short_clean_line() {
        let mut s = AppSettings::default();
        s.general.profile_name = "  Asha\u{7}\nKumar ".into();
        assert_eq!(s.clone().sanitized().general.profile_name, "AshaKumar");
        s.general.profile_name = "x".repeat(100);
        assert_eq!(s.sanitized().general.profile_name.chars().count(), 40);
    }

    #[test]
    fn profile_picture_is_kept_only_when_small_and_a_picture() {
        let mut s = AppSettings::default();
        s.general.profile_picture = "data:image/jpeg;base64,/9j/4AAQSkZJRg==".into();
        assert_eq!(s.clone().sanitized().general.profile_picture, "data:image/jpeg;base64,/9j/4AAQSkZJRg==");
        for bad in [
            "data:text/html;base64,PGgxPg==",
            "data:image/svg+xml;base64,PHN2Zz4=",
            "https://example.com/a.png",
            "data:image/png;base64,",
            "data:image/png;base64,abc\"onerror=\"x",
        ] {
            s.general.profile_picture = bad.into();
            assert!(s.clone().sanitized().general.profile_picture.is_empty(), "kept: {bad}");
        }
        s.general.profile_picture = format!("data:image/png;base64,{}", "A".repeat(PROFILE_PICTURE_MAX));
        assert!(s.sanitized().general.profile_picture.is_empty(), "an oversized picture must be dropped");
    }

    #[test]
    fn new_installs_start_with_the_plum_theme_and_no_autostart() {
        let s = AppSettings::default().sanitized();
        assert_eq!((s.appearance.theme.as_str(), s.appearance.accent.as_str()), ("plum", "theme"));
        assert!(!s.general.start_with_windows && s.general.profile_name.is_empty());
        let mut old = AppSettings::default();
        old.appearance.theme = "forest".into();
        assert_eq!(old.sanitized().appearance.theme, "forest", "an existing choice is kept");
    }
}
