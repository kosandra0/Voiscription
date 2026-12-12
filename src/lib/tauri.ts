// Typed wrappers around Tauri commands and events. The UI never talks to providers directly
// and never receives API keys.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export type Theme = "dark" | "light" | "system" | "lagoon" | "dusk" | "forest" | "rosewood" | "ember" | "mist" | "blossom";
/** Buttons of the window; "system": the title bar of Windows. */
export type TitleBar = "windows" | "traffic" | "pill" | "minimal" | "system";
export type Accent = "theme" | "slate" | "sage" | "amber" | "rose" | "violet";
export type InsertionMode = "live" | "onStop" | "preview";
/** Cloud providers that take an API key. */
export type ProviderId = "openai" | "gemini" | "anthropic" | "groq" | "openrouter" | "qwen";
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
    translucent: boolean;
  };
  audio: { inputDeviceId: string | null; autoFallback: boolean };
  voice: {
    shortcuts: { toggle: string; pushToTalk: string; widget: string };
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
    /** 0 = never stop by itself. */
    idleStopMinutes: number;
    /** The text model hears each phrase again (Gemini only). */
    listenAgain: boolean;
    learn: boolean;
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
      qwenLive: string;
      qwenFile: string;
      qwenText: string;
      groqFile: string;
      groqText: string;
      openrouterText: string;
    };
    enhancementEnabled: boolean;
    openaiLiveDelay: "minimal" | "low" | "medium" | "high" | "xhigh";
    qwenRegion: "intl" | "cn" | "eu" | "us";
    /** Downloaded speech model used by the "local" provider ("" = none). */
    localModel: string;
    deleteTempAudio: boolean;
  };
  performance: { lowResource: "auto" | "on" | "off"; maxConcurrentJobs: number; ffmpegThreads: number; pauseWhenHidden: boolean };
  media: { ffmpegDir: string | null; translateTo: string; script: "native" | "latin"; correct: boolean; speakers: boolean };
  general: { closeToTray: boolean; onboardingDone: boolean; runAsAdmin: boolean; statistics: boolean };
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
  /** Languages the translator offers; `latin`: written in Latin letters anyway. */
  languages: Array<{ code: string; name: string; latin: boolean }>;
}
/** Kept on this PC. `hidden`: removed by the user, never learned again. */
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
export type PricingClass = "freeLocal" | "freeTier" | "freeTrial" | "freeModelRouterKey" | "paid" | "unknown";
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
  auth: "none" | "apiKey";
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
  chunksDone: number;
  chunksTotal: number;
  error: string | null;
  transcriptId: string | null;
  durationMs: number | null;
  /** Start of the current part, and how long everything left should take from then (null: not known yet). */
  partStartedAt: number | null;
  expectedMs: number | null;
}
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
}
export interface Segment { id: string; sequence: number; text: string; startMs: number | null; endMs: number | null; speaker: string | null; isFinal: boolean }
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
  segments: Segment[];
  hasTimestamps: boolean;
}
export interface ListFilter {
  query?: string;
  sourceType?: string;
  provider?: string;
  favoritesOnly?: boolean;
  folder?: string | null;
  sort?: "newest" | "oldest" | "title";
  limit?: number;
  offset?: number;
}
/** One line of a ranking: an app, language, provider or source. An empty name is not known. */
export interface UsagePart { name: string; words: number; ms: number; sessions: number }
export interface UsageDay { date: string; words: number; ms: number }
export interface UsageSummary {
  words: number;
  ms: number;
  sessions: number;
  translated: number;
  activeDays: number;
  streak: number;
  days: UsageDay[];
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
export interface DictationSnapshot { state: DictationStatePayload | null; finalText: string; partial: string; startedAtMs: number | null }
export interface LevelPayload { source: "recording" | "dictation" | "monitor"; rms: number; peak: number }
export interface NoticePayload { level: "info" | "warning" | "error"; message: string }

export const api = {
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    invoke<{ settings: AppSettings; shortcuts: ShortcutResult[]; lowResourceActive: boolean }>("save_settings", { settings }),
  registerShortcuts: () => invoke<ShortcutResult[]>("register_shortcuts"),
  suspendShortcuts: () => invoke<void>("suspend_shortcuts"),
  appInfo: () => invoke<AppInfo>("app_info"),
  providerStatus: () => invoke<ProviderStatus[]>("provider_status"),
  saveApiKey: (provider: ProviderId, key: string) => invoke<void>("save_api_key", { provider, key }),
  removeApiKey: (provider: ProviderId) => invoke<void>("remove_api_key", { provider }),
  testProvider: (provider: ProviderId) => invoke<ProviderTest>("test_provider", { provider }),
  providerRegistry: () => invoke<RegistryProvider[]>("provider_registry"),
  /** Opens one of the provider's official pages in the browser. The address comes from the registry, not the UI. */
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
  startDictation: () => invoke<string>("start_dictation"),
  stopDictation: () => invoke<void>("stop_dictation"),
  cancelDictation: () => invoke<void>("cancel_dictation"),
  dictationActive: () => invoke<boolean>("dictation_active"),
  dictationMetrics: () => invoke<LatencyMetrics[]>("dictation_metrics"),
  dictationSnapshot: () => invoke<DictationSnapshot>("dictation_snapshot"),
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
  ffmpegStatus: () => invoke<FfmpegStatus>("ffmpeg_status"),
  importFiles: (paths: string[]) => invoke<JobInfo[]>("import_files", { paths }),
  listJobs: () => invoke<JobInfo[]>("list_jobs"),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
  retryJob: (id: string) => invoke<void>("retry_job", { id }),
  clearFinishedJobs: () => invoke<void>("clear_finished_jobs"),
  listTranscripts: (filter: ListFilter) => invoke<TranscriptSummary[]>("list_transcripts", { filter }),
  getTranscript: (id: string) => invoke<TranscriptDetail>("get_transcript", { id }),
  updateTranscriptText: (id: string, version: "original" | "enhanced", text: string) =>
    /** Returns how many misheard words the app learned from the edit. */
    invoke<number>("update_transcript_text", { id, version, text }),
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
  /** The last `days` days; 0 = everything. */
  usageSummary: (days: number) => invoke<UsageSummary>("usage_summary", { days }),
  clearUsage: () => invoke<void>("clear_usage"),
  renameSpeaker: (id: string, from: string, to: string) => invoke<void>("rename_speaker", { id, from, to }),
  selectTextVersion: (id: string, version: "original" | "enhanced") => invoke<void>("select_text_version", { id, version }),
  acceptEnhanced: (id: string, text: string) => invoke<void>("accept_enhanced", { id, text }),
  enhanceText: (text: string, preset: Preset, custom?: string, provider?: string) =>
    invoke<{ text: string; model: string; ms: number }>("enhance_text", { text, preset, custom: custom ?? null, provider: provider ?? null }),
  exportTranscript: (id: string, format: "txt" | "md" | "srt" | "vtt", path: string) =>
    invoke<void>("export_transcript", { id, format, path }),
};

export const EVENTS = {
  level: "audio-level",
  recording: "recording-state",
  dictation: "dictation-state",
  partial: "transcription-partial",
  final: "transcription-final",
  metrics: "dictation-metrics",
  job: "job-progress",
  providerError: "provider-error",
  notice: "app-notice",
  library: "library-changed",
  localInstall: "local-install-progress",
  closeRequested: "close-requested",
  settings: "settings-changed",
} as const;

/** Audio levels and unconfirmed words are sent to this window only while it is on screen. */
export function onVisible<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload), { target: { kind: "WebviewWindow", label: getCurrentWebviewWindow().label } });
}

export function on<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload));
}
