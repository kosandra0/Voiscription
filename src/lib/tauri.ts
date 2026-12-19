// Typed wrappers around Tauri commands and events. The UI never talks to providers directly
// and never receives API keys.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export type Theme = "plum" | "dark" | "light" | "system" | "lagoon" | "dusk" | "forest" | "rosewood" | "ember" | "mist" | "blossom" | "aurora" | "nebula" | "ocean" | "graphite" | "mint" | "lavender";
/** Buttons of the window; "system": the title bar of Windows. */
export type TitleBar = "windows" | "traffic" | "pill" | "minimal" | "system";
export type Accent = "theme" | "slate" | "sage" | "amber" | "rose" | "violet";
export type InsertionMode = "live" | "onStop" | "preview";
/** Cloud providers that take an API key, and the sign-in with a ChatGPT plan. */
export type ProviderId = "chatgpt" | "openai" | "gemini" | "anthropic" | "groq" | "openrouter" | "qwen" | "huggingface" | "cloudflare";
/** What a task can use: a cloud provider, the engine on this PC, or nothing yet. */
export type TaskProvider = ProviderId | "local" | "";
export type ModelUse = "live" | "file" | "text";

export interface AppSettings {
  appearance: {
    theme: Theme;
    accent: Accent;
    cornerRadius: number;
    /** Corners of the app window, 0 to 24 px. */
    windowRadius: number;
    titleBar: TitleBar;
    /** The sidebar shows only its icons. */
    sidebarCollapsed: boolean;
    density: "comfortable" | "compact";
    animations: boolean;
    animationSpeed: "slow" | "normal" | "fast";
    fontScale: number;
    /** One of the typefaces in `lib/fonts.ts`. */
    fontFamily: string;
    translucent: boolean;
  };
  audio: { inputDeviceId: string | null; autoFallback: boolean; channel: "mix" | "left" | "right"; noise: "off" | "noise" | "voice" };
  voice: {
    /** `cancel` works only while voice typing runs and may be a single key such as Escape. */
    shortcuts: { toggle: string; pushToTalk: string; widget: string; cancel: string };
    pushToTalkEnabled: boolean;
    insertionMode: InsertionMode;
    language: string;
    vocabulary: string[];
    sounds: boolean;
    widgetEnabled: boolean;
    targetPolicy: "current" | "original";
    clipboardFallback: boolean;
    saveHistory: boolean;
    /** Punctuation, quotation marks and small grammar fixes by the live provider's text model. */
    smartFormat: boolean;
    /** light: punctuation and small slips; full: whole sentences and misheard words. */
    correction: "light" | "full";
    /** Language code, "" = do not translate. */
    translateTo: string;
    script: "native" | "latin";
    /** Who corrects and translates the text; "" = the provider that transcribes. */
    writer: string;
    /** 0 = never stop by itself. */
    idleStopMinutes: number;
    /** The text model hears each phrase again (Gemini only). */
    listenAgain: boolean;
    /** The chosen text model answers first, instead of Gemini's quick one. */
    careful: boolean;
    learn: boolean;
    /** Cancelling types the words recognised so far. */
    cancelTypes: boolean;
    /** Size of the floating widget in percent, 60 to 130. */
    widgetSize: number;
    widgetCompact: boolean;
  };
  recording: { folder: string | null; autoTitle: boolean; confirmDelete: boolean };
  ai: {
    liveProvider: TaskProvider;
    fileProvider: TaskProvider;
    enhanceProvider: TaskProvider;
    models: {
      openaiLive: string;
      openaiFile: string;
      openaiText: string;
      geminiLive: string;
      geminiFile: string;
      geminiText: string;
      claudeText: string;
      chatgptText: string;
      qwenLive: string;
      qwenFile: string;
      qwenText: string;
      groqFile: string;
      groqText: string;
      openrouterText: string;
      huggingfaceFile: string;
      huggingfaceText: string;
      cloudflareFile: string;
      cloudflareText: string;
    };
    enhancementEnabled: boolean;
    openaiLiveDelay: "minimal" | "low" | "medium" | "high" | "xhigh";
    qwenRegion: "intl" | "cn" | "eu" | "us";
    /** 32 letters and digits from the Cloudflare dashboard; "" = not entered. Not a secret. */
    cloudflareAccount: string;
    /** Downloaded speech model used by the "local" provider ("" = none). */
    localModel: string;
    deleteTempAudio: boolean;
  };
  performance: { lowResource: "auto" | "on" | "off"; maxConcurrentJobs: number; ffmpegThreads: number; pauseWhenHidden: boolean };
  media: { ffmpegDir: string | null; translateTo: string; script: "native" | "latin"; writer: string; correct: boolean; speakers: boolean };
  general: { closeToTray: boolean; onboardingDone: boolean; runAsAdmin: boolean; statistics: boolean; autoUpdate: boolean; startWithWindows: boolean; profileName: string; profilePicture: string };
}

export interface AppError {
  kind: string;
  message: string;
  providerKind?: string;
  provider?: string;
  retryable?: boolean;
}

export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as AppError).message);
  return String(e);
}

export interface ShortcutResult { action: string; accelerator: string; ok: boolean; error: string | null }
export interface SystemInfo { totalMemoryMb: number; availableMemoryMb: number; logicalCpus: number; lowResourceRecommended: boolean; elevated: boolean }
export interface AppInfo {
  version: string;
  dataDir: string;
  defaultRecordingsDir: string;
  logDir: string;
  lowResourceActive: boolean;
  system: SystemInfo;
  /** Windows reports an internet connection. */
  online: boolean;
  /** Languages the translator offers; `latin`: written in Latin letters anyway. */
  languages: Array<{ code: string; name: string; latin: boolean }>;
}
/** Kept on this device and, with sync on, in the account. `hidden`: removed by the user, never learned again. */
export interface Learned {
  corrections: Array<{ heard: string; meant: string; count: number; always: boolean }>;
  names: Array<{ value: string; count: number; hidden: boolean }>;
  languages: Array<{ value: string; count: number; hidden: boolean }>;
}
export interface ProviderTestRecord { ok: boolean; at: string; message: string | null; models: ModelInfo[] }
/** What live sessions with the saved key have proved, each with its own time. */
export interface LiveRecord { model: string; sessionOkAt: string | null; speechOkAt: string | null; errorAt: string | null; error: string | null }
/** Key presence only (the key never reaches the UI) plus what has been tested with that key. */
export interface ProviderStatus { provider: ProviderId; hasKey: boolean; lastTest: ProviderTestRecord | null; live: LiveRecord | null }
export interface ModelInfo { id: string; uses: ModelUse[]; free: boolean }

export type Capability = "liveTranscription" | "fileTranscription" | "textEnhancement" | "localOfflineTranscription";
export type PricingClass = "freeLocal" | "freeTier" | "freeTrial" | "freeModelRouterKey" | "paid" | "plan" | "unknown";
export interface RegistryModel {
  id: string;
  name: string;
  useFor: ModelUse;
  streaming: "true" | "fileOnly" | "text";
  pricing: PricingClass;
  languages: string | null;
  timestamps: boolean;
  note: string;
}
export interface RegistryProvider {
  id: string;
  name: string;
  summary: string;
  integration: "available" | "notIntegrated";
  auth: "none" | "apiKey" | "account";
  capabilities: Capability[];
  pricing: PricingClass;
  pricingNote: string;
  checked: string;
  dataNote: string;
  setup: string;
  multilingual: boolean;
  discovery: boolean;
  testNote: string;
  regions: Array<{ id: string; name: string; note: string }>;
  keyUrl: string | null;
  docsUrl: string;
  pricingUrl: string | null;
  termsUrl: string | null;
  privacyUrl: string | null;
  models: RegistryModel[];
}
export type ProviderLink = "key" | "docs" | "pricing" | "terms" | "privacy";

export interface LocalModel {
  id: string;
  name: string;
  language: string;
  languageCode: string;
  quality: string;
  measured: string;
  downloadBytes: number;
  diskBytes: number;
  installed: boolean;
  loaded: boolean;
}
export interface InstallProgress { modelId: string; phase: "engine" | "model" | "unpacking"; done: number; total: number }
export interface LocalStatus {
  engineInstalled: boolean;
  engineVersion: string;
  engineDownloadBytes: number;
  folder: string;
  models: LocalModel[];
  installing: InstallProgress | null;
}
export interface ProviderTest { provider: string; ok: boolean; models: ModelInfo[] }
/** One take of the microphone, as base64 WAV files: as it is, and with each kind of noise cancellation. */
export interface NoisePreview { off: string; noise: string; voice: string }
export interface InputDevice { id: string; name: string; isDefault: boolean; sampleRate: number | null; channels: number | null }

export interface RecordingStatus {
  state: "idle" | "recording" | "paused";
  id: string | null;
  title: string | null;
  durationMs: number;
  device: string | null;
  sampleRate: number | null;
  droppedChunks: number;
}
export interface Recording {
  id: string;
  title: string;
  filePath: string;
  format: string;
  durationMs: number | null;
  sampleRate: number | null;
  channels: number | null;
  fileSizeBytes: number | null;
  createdAt: string;
  updatedAt: string;
  isFavorite: boolean;
  fileExists: boolean;
}
export interface JobInfo {
  id: string;
  title: string;
  sourcePath: string;
  sourceType: string;
  sourceId: string | null;
  provider: string;
  model: string;
  status: "queued" | "preparing" | "transcribing" | "completed" | "failed" | "cancelled";
  stage: string;
  /** Something to know while it goes on, for example that another model took over. */
  note: string | null;
  chunksDone: number;
  chunksTotal: number;
  error: string | null;
  transcriptId: string | null;
  durationMs: number | null;
  /** Start of the current part, and how long everything left should take from then (null: not known yet). */
  partStartedAt: number | null;
  expectedMs: number | null;
}
export interface TrayState { active: boolean; widget: boolean }
export interface FfmpegStatus { found: boolean; ffmpegPath: string | null; ffprobePath: string | null; version: string | null; source: string | null }
export interface TranscriptSummary {
  id: string;
  title: string;
  sourceType: "dictation" | "recording" | "file" | string;
  preview: string;
  provider: string;
  model: string;
  durationMs: number | null;
  status: string;
  createdAt: string;
  updatedAt: string;
  isFavorite: boolean;
  hasEnhanced: boolean;
  folder: string | null;
  /** ISO 639-1 codes: named by the provider, otherwise estimated from the text on this PC. */
  languages: string[];
  /** Where it was made: "pc" or "mobile"; null for transcripts made before this was recorded (all on a PC). */
  device: "pc" | "mobile" | null;
}
export interface Segment { id: string; sequence: number; text: string; startMs: number | null; endMs: number | null; speaker: string | null; isFinal: boolean }
export interface Translation { language: string; text: string; outdated: boolean; createdAt: string }
export interface TranslationProgress { id: string; done: number; total: number }
export interface TranscriptDetail {
  id: string;
  title: string;
  sourceType: string;
  sourceId: string | null;
  sourcePath: string | null;
  originalText: string;
  enhancedText: string | null;
  selectedTextVersion: "original" | "enhanced";
  detectedLanguage: string | null;
  languages: string[];
  provider: string;
  model: string;
  durationMs: number | null;
  status: string;
  createdAt: string;
  updatedAt: string;
  isFavorite: boolean;
  folder: string | null;
  device: "pc" | "mobile" | null;
  segments: Segment[];
  translations: Translation[];
  hasTimestamps: boolean;
}
export interface ListFilter {
  query?: string;
  sourceType?: string;
  provider?: string;
  /** Made at or after this time (ISO, UTC). Empty = any. */
  since?: string;
  favoritesOnly?: boolean;
  folder?: string | null;
  sort?: "newest" | "oldest" | "title";
  limit?: number;
  offset?: number;
}
/** One line of a ranking: an app, language, provider or source. An empty name is not known. */
export interface UsagePart { name: string; words: number; ms: number; sessions: number }
export interface UsageDay { date: string; words: number; ms: number }
export interface UsageSlot { at: string; minutes: number; words: number; ms: number }
export interface UsageSummary {
  words: number;
  ms: number;
  sessions: number;
  translated: number;
  activeDays: number;
  streak: number;
  days: UsageDay[];
  /** Parts of the last hour or of today; empty for longer periods. */
  slots: UsageSlot[];
  apps: UsagePart[];
  languages: UsagePart[];
  sources: UsagePart[];
  providers: UsagePart[];
}
export interface LatencyMetrics {
  sessionId: string;
  provider: string;
  model: string;
  captureStartedMs: number | null;
  socketReadyMs: number | null;
  firstAudioSentMs: number | null;
  firstPartialMs: number | null;
  firstFinalMs: number | null;
  completedMs: number | null;
  droppedAudioChunks: number;
  utterances: number;
}
export type Preset =
  | "cleanup"
  | "grammar"
  | "translate"
  | "englishLetters"
  | "ownScript"
  | "removeFillers"
  | "formal"
  | "casual"
  | "professional"
  | "notes"
  | "email"
  | "paragraphs"
  | "summary"
  | "actionItems"
  | "custom";

export type LiveStage =
  | "idle"
  | "connecting"
  | "authenticating"
  | "sendingSetup"
  | "awaitingSetupComplete"
  | "loadingModel"
  | "ready"
  | "streaming"
  | "reconnecting"
  | "closing"
  | "completed"
  | "failed";

export interface DictationStatePayload {
  sessionId: string;
  state: "connecting" | "listening" | "finishing" | "idle" | "error" | "cancelled";
  stage: LiveStage;
  /** How far on-device recognition is behind the speaker (a second or more). */
  lagMs: number | null;
  provider: string;
  mode: InsertionMode;
  text: string | null;
  error: string | null;
  device: string | null;
}
/** `goesOn`: the text continues the sentence before it, whose full stop goes. */
export interface TextPayload { sessionId: string; itemId: string; text: string; goesOn: boolean }
export interface DictationSnapshot { state: DictationStatePayload | null; finalText: string; partial: string; startedAtMs: number | null; paused: boolean }
export interface LevelPayload { source: "recording" | "dictation" | "monitor"; rms: number; peak: number }
export interface NoticePayload { level: "info" | "warning" | "error"; message: string }

/** Android only: what the floating button needs, and whether it is on. */
export interface PhoneStatus {
  android: boolean;
  overlay: boolean;
  /** The Voiscription voice keyboard is turned on in Android's keyboard settings. */
  keyboard: boolean;
  bubble: boolean;
  /** The dot stays after Voiscription is removed from Recent apps. */
  keep: boolean;
  /** The Voiscription keyboard is the keyboard in use. */
  chosen: boolean;
  /** A tap on the dot copies the words instead of writing them into the text box. */
  copies: boolean;
  /** This APK can type directly into text boxes (the one on the website cannot). */
  direct: boolean;
  /** Direct typing is turned on in Android's accessibility settings. */
  typing: boolean;
  microphone: boolean;
  notifications: boolean;
  /** Battery saving does not hold Voiscription back. */
  battery: boolean;
}

export type PhoneSetting = "overlay" | "app" | "keyboard" | "pick" | "battery" | "autostart" | "typing" | "microphone" | "notifications";

/** Android only: how the floating dot looks. */
export interface DotLook {
  size: number;
  opacity: number;
  style: "glass" | "ring" | "mic";
}

export const api = {
  phoneStatus: () => invoke<PhoneStatus>("phone_status"),
  phoneOpenSetting: (which: PhoneSetting) => invoke<void>("phone_open_setting", { which }),
  phoneSetBubble: (on: boolean) => invoke<PhoneStatus>("phone_set_bubble", { on }),
  phoneSetKeepDot: (on: boolean) => invoke<PhoneStatus>("phone_set_keep_dot", { on }),
  phoneSetDotCopies: (on: boolean) => invoke<PhoneStatus>("phone_set_dot_copies", { on }),
  phoneSetBars: (colour: string, light: boolean) => invoke<void>("phone_set_bars", { colour, light }),
  phoneDotLook: () => invoke<DotLook>("phone_dot_look"),
  phoneSetDotLook: (look: DotLook, accent: string, accent2: string) => invoke<void>("phone_set_dot_look", { look, accent, accent2 }),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    invoke<{ settings: AppSettings; shortcuts: ShortcutResult[]; lowResourceActive: boolean }>("save_settings", { settings }),
  registerShortcuts: () => invoke<ShortcutResult[]>("register_shortcuts"),
  suspendShortcuts: () => invoke<void>("suspend_shortcuts"),
  appInfo: () => invoke<AppInfo>("app_info"),
  providerStatus: () => invoke<ProviderStatus[]>("provider_status"),
  saveApiKey: (provider: ProviderId, key: string) => invoke<void>("save_api_key", { provider, key }),
  removeApiKey: (provider: ProviderId) => invoke<void>("remove_api_key", { provider }),
  /** Opens the browser and resolves when the sign-in is complete. */
  chatgptSignIn: () => invoke<void>("chatgpt_sign_in"),
  cancelChatgptSignIn: () => invoke<void>("cancel_chatgpt_sign_in"),
  testProvider: (provider: ProviderId) => invoke<ProviderTest>("test_provider", { provider }),
  providerRegistry: () => invoke<RegistryProvider[]>("provider_registry"),
  /** Opens one of the provider's official pages in the browser. The address comes from the registry, not the UI. */
  openAboutLink: (link: string) => invoke<void>("open_about_link", { link }),
  openProviderLink: (provider: string, link: ProviderLink) => invoke<void>("open_provider_link", { provider, link }),
  testLiveSession: (provider: string) => invoke<void>("test_live_session", { provider }),
  liveDiagnosticsReport: () => invoke<string | null>("live_diagnostics_report"),
  localStatus: () => invoke<LocalStatus>("local_status"),
  installLocalModel: (id: string) => invoke<void>("install_local_model", { id }),
  cancelLocalInstall: () => invoke<void>("cancel_local_install"),
  removeLocalModel: (id: string) => invoke<void>("remove_local_model", { id }),
  listInputDevices: () => invoke<InputDevice[]>("list_input_devices"),
  startMicTest: (deviceId: string | null) => invoke<string>("start_mic_test", { deviceId }),
  stopMicTest: () => invoke<void>("stop_mic_test"),
  previewNoise: (deviceId: string | null) => invoke<NoisePreview>("preview_noise", { deviceId }),
  startDictation: () => invoke<string>("start_dictation"),
  stopDictation: () => invoke<void>("stop_dictation"),
  cancelDictation: () => invoke<void>("cancel_dictation"),
  pauseDictation: (paused: boolean) => invoke<void>("pause_dictation", { paused }),
  dictationActive: () => invoke<boolean>("dictation_active"),
  dictationMetrics: () => invoke<LatencyMetrics[]>("dictation_metrics"),
  dictationSnapshot: () => invoke<DictationSnapshot>("dictation_snapshot"),
  trayState: () => invoke<TrayState>("tray_state"),
  trayMenuReady: (width: number, height: number) => invoke<void>("tray_menu_ready", { width, height }),
  trayAction: (action: string) => invoke<void>("tray_action", { action }),
  setWidgetVisible: (visible: boolean) => invoke<void>("set_widget_visible", { visible }),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  restartAsAdmin: () => invoke<void>("restart_as_admin"),
  quitApp: () => invoke<void>("quit_app"),
  showMainWindow: () => invoke<void>("show_main_window"),
  recordingStatus: () => invoke<RecordingStatus>("recording_status"),
  startRecording: (title?: string) => invoke<RecordingStatus>("start_recording", { title: title ?? null }),
  pauseRecording: (paused: boolean) => invoke<RecordingStatus>("pause_recording", { paused }),
  stopRecording: () => invoke<Recording | null>("stop_recording"),
  discardRecording: () => invoke<void>("discard_recording"),
  listRecordings: (query = "", favoritesOnly = false, limit = 100, offset = 0) =>
    invoke<Recording[]>("list_recordings", { query, favoritesOnly, limit, offset }),
  renameRecording: (id: string, title: string) => invoke<void>("rename_recording", { id, title }),
  favoriteRecording: (id: string, favorite: boolean) => invoke<void>("favorite_recording", { id, favorite }),
  deleteRecording: (id: string) => invoke<void>("delete_recording", { id }),
  openRecordingExternal: (id: string, reveal = false) => invoke<void>("open_recording_external", { id, reveal }),
  transcribeRecording: (id: string) => invoke<JobInfo>("transcribe_recording", { id }),
  /** Saves a copy; the ending of `path` decides the format. */
  exportRecording: (id: string, path: string) => invoke<void>("export_recording", { id, path }),
  ffmpegStatus: () => invoke<FfmpegStatus>("ffmpeg_status"),
  importFiles: (paths: string[]) => invoke<JobInfo[]>("import_files", { paths }),
  listJobs: () => invoke<JobInfo[]>("list_jobs"),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
  retryJob: (id: string) => invoke<void>("retry_job", { id }),
  clearFinishedJobs: () => invoke<void>("clear_finished_jobs"),
  listTranscripts: (filter: ListFilter) => invoke<TranscriptSummary[]>("list_transcripts", { filter }),
  getTranscript: (id: string) => invoke<TranscriptDetail>("get_transcript", { id }),
  /** `version`: "original", "enhanced" or "translation:<language>". */
  updateTranscriptText: (id: string, version: string, text: string) => invoke<void>("update_transcript_text", { id, version, text }),
  /** Returns how many misheard words the app learned from a finished edit. */
  learnFromEdit: (before: string, after: string) => invoke<number>("learn_from_edit", { before, after }),
  /** The file a transcript was made from, or null when it is gone. */
  transcriptAudio: (id: string) => invoke<string | null>("transcript_audio", { id }),
  transcribeAgain: (id: string) => invoke<JobInfo>("transcribe_again", { id }),
  transcriptProviders: () => invoke<string[]>("transcript_providers"),
  getLearned: () => invoke<Learned>("get_learned"),
  setCorrection: (heard: string, meant: string, always: boolean) => invoke<Learned>("set_correction", { heard, meant, always }),
  forgetLearned: (kind: "correction" | "name" | "language", value: string, meant?: string) =>
    invoke<Learned>("forget_learned", { kind, value, meant: meant ?? null }),
  clearLearned: () => invoke<Learned>("clear_learned"),
  renameTranscript: (id: string, title: string) => invoke<void>("rename_transcript", { id, title }),
  favoriteTranscript: (id: string, favorite: boolean) => invoke<void>("favorite_transcript", { id, favorite }),
  setTranscriptFolder: (id: string, folder: string | null) => invoke<void>("set_transcript_folder", { id, folder }),
  listFolders: () => invoke<string[]>("list_folders"),
  deleteTranscript: (id: string) => invoke<void>("delete_transcript", { id }),
  clearHistory: () => invoke<number>("clear_history"),
  /** "hour", "today" or a number of days; "0" = everything. */
  usageSummary: (period: string) => invoke<UsageSummary>("usage_summary", { period }),
  /** Returns how many parts could not be translated. */
  translateTranscript: (id: string, language: string) => invoke<number>("translate_transcript", { id, language }),
  /** The original words in English letters, made on this PC. False: this alphabet needs the AI provider. */
  englishLetters: (id: string) => invoke<boolean>("english_letters", { id }),
  deleteTranslation: (id: string, language: string) => invoke<void>("delete_translation", { id, language }),
  /** Recording id → id of the newest transcript made from it. */
  recordingTranscripts: () => invoke<Record<string, string>>("recording_transcripts"),
  clearUsage: () => invoke<void>("clear_usage"),
  renameSpeaker: (id: string, from: string, to: string) => invoke<void>("rename_speaker", { id, from, to }),
  selectTextVersion: (id: string, version: "original" | "enhanced") => invoke<void>("select_text_version", { id, version }),
  acceptEnhanced: (id: string, text: string) => invoke<void>("accept_enhanced", { id, text }),
  enhanceText: (text: string, preset: Preset, custom?: string, provider?: string) =>
    invoke<{ text: string; model: string; ms: number }>("enhance_text", { text, preset, custom: custom ?? null, provider: provider ?? null }),
  exportTranscript: (id: string, format: "txt" | "md" | "srt" | "vtt", path: string, language: string | null = null) =>
    invoke<void>("export_transcript", { id, format, path, language }),
};

export const EVENTS = {
  level: "audio-level",
  recording: "recording-state",
  dictation: "dictation-state",
  dictationPaused: "dictation-paused",
  partial: "transcription-partial",
  final: "transcription-final",
  metrics: "dictation-metrics",
  job: "job-progress",
  providerError: "provider-error",
  notice: "app-notice",
  library: "library-changed",
  usage: "usage-changed",
  translation: "translation-progress",
  localInstall: "local-install-progress",
  closeRequested: "close-requested",
  settings: "settings-changed",
  openPage: "open-page",
  connection: "connection-changed",
  cloud: "cloud-changed",
  update: "update-changed",
} as const;

/** Audio levels and unconfirmed words are sent to this window only while it is on screen. */
export function onVisible<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload), { target: { kind: "WebviewWindow", label: getCurrentWebviewWindow().label } });
}

export function on<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload));
}
