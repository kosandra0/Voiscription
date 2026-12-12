import { create } from "zustand";
import {
  api,
  errorMessage,
  type AppInfo,
  type AppSettings,
  type DictationStatePayload,
  type JobInfo,
  type ProviderStatus,
  type RecordingStatus,
  type ShortcutResult,
} from "./lib/tauri";

export type Page = "dashboard" | "voice" | "studio" | "files" | "library" | "enhance" | "providers" | "settings";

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
  dictation: DictationStatePayload | null;
  livePartial: string;
  /** Utterance the partial belongs to: a final only clears the partial of its own utterance. */
  livePartialId: string;
  liveFinals: string[];
  recording: RecordingStatus | null;
  jobs: JobInfo[];
  shortcutProblems: ShortcutResult[];
  toasts: Toast[];
  libraryVersion: number;
  closePrompt: boolean;
  go: (page: Page, libraryOpenId?: string | null) => void;
  toast: (level: Toast["level"], message: string) => void;
  dismissToast: (id: number) => void;
  loadAll: () => Promise<void>;
  refreshProviders: () => Promise<void>;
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
  dictation: null,
  livePartial: "",
  livePartialId: "",
  liveFinals: [],
  recording: null,
  jobs: [],
  shortcutProblems: [],
  toasts: [],
  libraryVersion: 0,
  closePrompt: false,
  go: (page, libraryOpenId = null) => set({ page, libraryOpenId }),
  toast: (level, message) => {
    const id = ++toastId;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { id, level, message }] }));
    window.setTimeout(() => get().dismissToast(id), level === "error" ? 9000 : 4500);
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
  loadAll: async () => {
    const [settings, appInfo, providers, recording, jobs, shortcuts] = await Promise.all([
      api.getSettings(),
      api.appInfo(),
      api.providerStatus(),
      api.recordingStatus(),
      api.listJobs(),
      api.registerShortcuts().catch(() => [] as ShortcutResult[]),
    ]);
    set({ settings, appInfo, providers, recording, jobs, shortcutProblems: shortcuts.filter((r) => !r.ok) });
  },
  refreshProviders: async () => {
    try {
      set({ providers: await api.providerStatus() });
    } catch (e) {
      get().toast("error", errorMessage(e));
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

export function hasKey(providers: ProviderStatus[], id: string): boolean {
  return providers.some((p) => p.provider === id && p.hasKey);
}

/** High-frequency audio levels live in their own store so meters don't re-render pages. */
export const useLevel = create<{ source: string; rms: number; peak: number; at: number }>(() => ({ source: "", rms: 0, peak: 0, at: 0 }));