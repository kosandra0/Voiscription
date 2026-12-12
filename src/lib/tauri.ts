// Typed wrappers around Tauri commands and events. The UI never talks to providers directly
// and never receives API keys.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Theme = "dark" | "light" | "system";
export type Accent = "slate" | "sage" | "amber" | "rose" | "violet";
export type InsertionMode = "live" | "onStop" | "preview";
export type ProviderId = "openai" | "gemini" | "anthropic";
export type TranscriptionProvider = "openai" | "gemini" | "";

export interface AppSettings {
  appearance: {
    theme: Theme;
    accent: Accent;
    cornerRadius: number;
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
  };
  recording: { folder: string | null; autoTitle: boolean; confirmDelete: boolean };
  ai: {
    liveProvider: TranscriptionProvider;
    fileProvider: TranscriptionProvider;
    enhanceProvider: ProviderId | "";
    models: {
      openaiLive: string;
      openaiFile: string;
      openaiText: string;
      geminiLive: string;
      geminiFile: string;
      geminiText: string;
      claudeText: string;
    };
    enhancementEnabled: boolean;
    openaiLiveDelay: "minimal" | "low" | "medium" | "high" | "xhigh";
    deleteTempAudio: boolean;
  };
  performance: { lowResource: "auto" | "on" | "off"; maxConcurrentJobs: number; ffmpegThreads: number; pauseWhenHidden: boolean };
  media: { ffmpegDir: string | null };
  general: { closeToTray: boolean; onboardingDone: boolean };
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
export interface SystemInfo { totalMemoryMb: number; availableMemoryMb: number; logicalCpus: number; lowResourceRecommended: boolean }
export interface AppInfo {
  version: string;
  dataDir: string;
  defaultRecordingsDir: string;
  logDir: string;
  lowResourceActive: boolean;
  system: SystemInfo;
}
export interface ProviderTestRecord { ok: boolean; at: string; message: string | null; models: ModelInfo[] }
/** Key presence only (the key never reaches the UI) plus the last connection test with that key. */
export interface ProviderStatus { provider: ProviderId; hasKey: boolean; lastTest: ProviderTestRecord | null }
export interface ModelInfo { id: string; uses: Array<"live" | "file" | "text"> }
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
export interface LibraryStats { transcripts: number; dictations: number; recordings: number; totalWords: number }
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

export interface DictationStatePayload {
  sessionId: string;
  state: "connecting" | "listening" | "finishing" | "idle" | "error" | "cancelled";
  provider: string;
  mode: InsertionMode;
  text: string | null;
  error: string | null;
  device: string | null;
}
export interface TextPayload { sessionId: string; itemId: string; text: string }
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
    invoke<void>("update_transcript_text", { id, version, text }),
  renameTranscript: (id: string, title: string) => invoke<void>("rename_transcript", { id, title }),
  favoriteTranscript: (id: string, favorite: boolean) => invoke<void>("favorite_transcript", { id, favorite }),
  setTranscriptFolder: (id: string, folder: string | null) => invoke<void>("set_transcript_folder", { id, folder }),
  listFolders: () => invoke<string[]>("list_folders"),
  deleteTranscript: (id: string) => invoke<void>("delete_transcript", { id }),
  clearHistory: () => invoke<number>("clear_history"),
  libraryStats: () => invoke<LibraryStats>("library_stats"),
  selectTextVersion: (id: string, version: "original" | "enhanced") => invoke<void>("select_text_version", { id, version }),
  acceptEnhanced: (id: string, text: string) => invoke<void>("accept_enhanced", { id, text }),
  enhanceText: (text: string, preset: Preset, custom?: string, provider?: string) =>
    invoke<string>("enhance_text", { text, preset, custom: custom ?? null, provider: provider ?? null }),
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
  closeRequested: "close-requested",
  settings: "settings-changed",
} as const;

export function on<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => handler(e.payload));
}
