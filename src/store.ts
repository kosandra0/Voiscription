import { create } from "zustand";
import type { Question } from "./lib/ask";
import { cloud, type UpdateStatus } from "./lib/cloud";
import { LATIN } from "./lib/formatting";
import {
  api,
  errorMessage,
  type AppInfo,
  type AppSettings,
  type DictationStatePayload,
  type JobInfo,
  type LocalStatus,
  type ProviderStatus,
  type RecordingStatus,
  type RegistryProvider,
  type ShortcutResult,
} from "./lib/tauri";

export type Page = "dashboard" | "voice" | "studio" | "files" | "library" | "enhance" | "providers" | "settings" | "updates" | "guide" | "statistics" | "about" | "cloud";

export interface Toast {
  id: number;
  level: "info" | "success" | "warning" | "error";
  message: string;
}

interface Store {
  page: Page;
  libraryOpenId: string | null;
  settings: AppSettings | null;
  appInfo: AppInfo | null;
  providers: ProviderStatus[];
  registry: RegistryProvider[];
  local: LocalStatus | null;
  dictation: DictationStatePayload | null;
  dictationPaused: boolean;
  livePartial: string;
  /** Utterance the partial belongs to: a final only clears the partial of its own utterance. */
  livePartialId: string;
  /** Confirmed words of the running or last session. */
  liveText: string;
  recording: RecordingStatus | null;
  jobs: JobInfo[];
  shortcutProblems: ShortcutResult[];
  toasts: Toast[];
  libraryVersion: number;
  closePrompt: boolean;
  online: boolean;
  /** The user closed the message about the missing connection. */
  offlineSeen: boolean;
  /** A yes/no question on screen (see lib/ask.ts). */
  question: Question | null;
  /** The reminder about a newer version. */
  update: UpdateStatus | null;
  /** Show the "new version" pop-up now (the user pressed "Check for updates"). */
  updatePrompt: boolean;
  /** Lives here so a translation keeps its progress after the page is left. */
  translating: { id: string; language: string; done: number; total: number } | null;
  translate: (id: string, language: string) => Promise<boolean>;
  go: (page: Page, libraryOpenId?: string | null) => void;
  toast: (level: Toast["level"], message: string) => void;
  dismissToast: (id: number) => void;
  loadAll: () => Promise<void>;
  refreshProviders: () => Promise<void>;
  refreshLocal: () => Promise<void>;
  /** Lives in the store so a download keeps reporting after the page is left. */
  installLocal: (id: string) => Promise<void>;
  saveSettings: (next: AppSettings) => Promise<boolean>;
  updateSettings: (mut: (s: AppSettings) => void) => Promise<boolean>;
}

let toastId = 0;

export const useStore = create<Store>((set, get) => ({
  page: "dashboard",
  libraryOpenId: null,
  settings: null,
  appInfo: null,
  providers: [],
  registry: [],
  local: null,
  dictation: null,
  dictationPaused: false,
  livePartial: "",
  livePartialId: "",
  liveText: "",
  recording: null,
  jobs: [],
  shortcutProblems: [],
  toasts: [],
  libraryVersion: 0,
  closePrompt: false,
  online: true,
  offlineSeen: false,
  question: null,
  update: null,
  updatePrompt: false,
  translating: null,
  translate: async (id, language) => {
    if (get().translating) {
      get().toast("info", "Another translation is still running.");
      return false;
    }
    set({ translating: { id, language, done: 0, total: 0 } });
    try {
      const kept = await api.translateTranscript(id, language);
      const done = language === LATIN ? "Written in English letters" : "Translated";
      get().toast(kept ? "warning" : "success", kept ? `${done}, except for ${kept === 1 ? "one part" : `${kept} parts`} that could not be improved. Try again later.` : done);
      return true;
    } catch (e) {
      get().toast("error", errorMessage(e));
      return false;
    } finally {
      set({ translating: null });
    }
  },
  go: (page, libraryOpenId = null) => set({ page, libraryOpenId }),
  toast: (level, message) => {
    const id = ++toastId;
    // The same problem can be reported by the action and by an event: one message is enough.
    set((s) => ({ toasts: [...s.toasts.filter((t) => t.message !== message).slice(-3), { id, level, message }] }));
    window.setTimeout(() => get().dismissToast(id), level === "error" ? 9000 : 4500);
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
  loadAll: async () => {
    const [settings, appInfo, providers, recording, jobs, registry, local, shortcuts] = await Promise.all([
      api.getSettings(),
      api.appInfo(),
      api.providerStatus(),
      api.recordingStatus(),
      api.listJobs(),
      api.providerRegistry(),
      api.localStatus(),
      api.registerShortcuts().catch(() => [] as ShortcutResult[]),
    ]);
    set({ settings, appInfo, online: appInfo.online, providers, recording, jobs, registry, local, shortcutProblems: shortcuts.filter((r) => !r.ok) });
    // A newer version may have been found before the page was ready.
    cloud.updateStatus().then((update) => set({ update })).catch(() => {});
  },
  refreshProviders: async () => {
    try {
      set({ providers: await api.providerStatus() });
    } catch (e) {
      get().toast("error", errorMessage(e));
    }
  },
  refreshLocal: async () => {
    try {
      set({ local: await api.localStatus() });
    } catch (e) {
      get().toast("error", errorMessage(e));
    }
  },
  installLocal: async (id) => {
    const name = get().local?.models.find((m) => m.id === id)?.name ?? id;
    set((s) => (s.local ? { local: { ...s.local, installing: { modelId: id, phase: "engine", done: 0, total: 0 } } } : {}));
    try {
      await api.installLocalModel(id);
      set({ settings: await api.getSettings() });
      get().toast("success", `${name} is ready to use offline.`);
    } catch (e) {
      const cancelled = (e as { kind?: string })?.kind === "cancelled";
      get().toast(cancelled ? "info" : "error", cancelled ? "Download cancelled. Nothing was kept." : errorMessage(e));
    } finally {
      await get().refreshLocal();
    }
  },
  saveSettings: async (next) => {
    try {
      const r = await api.saveSettings(next);
      set((s) => ({
        settings: r.settings,
        appInfo: s.appInfo ? { ...s.appInfo, lowResourceActive: r.lowResourceActive } : s.appInfo,
        shortcutProblems: r.shortcuts.length ? r.shortcuts.filter((x) => !x.ok) : s.shortcutProblems,
      }));
      const bad = r.shortcuts.filter((x) => !x.ok);
      if (bad.length) get().toast("warning", bad.map((b) => `${b.accelerator}: ${b.error}`).join(" "));
      return true;
    } catch (e) {
      get().toast("error", errorMessage(e));
      return false;
    }
  },
  updateSettings: async (mut) => {
    const cur = get().settings;
    if (!cur) return false;
    const next = structuredClone(cur);
    mut(next);
    set({ settings: next }); // optimistic; reverted below on failure
    const ok = await get().saveSettings(next);
    if (!ok) set({ settings: cur });
    return ok;
  },
}));

/** High-frequency audio levels live in their own store so meters don't re-render pages. */
export const useLevel = create<{ source: string; rms: number; peak: number; at: number }>(() => ({ source: "", rms: 0, peak: 0, at: 0 }));