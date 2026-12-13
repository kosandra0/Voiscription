import type { AppSettings, LocalStatus, ModelUse, ProviderId, ProviderStatus } from "./tauri";

export type ProviderStateKind = "notSelected" | "noKey" | "noModel" | "untested" | "tested" | "verified" | "ready" | "failed";

export interface ProviderState {
  kind: ProviderStateKind;
  label: string;
  tone: "neutral" | "good" | "warn" | "bad";
}

type Ai = AppSettings["ai"];

/** Settings key that holds the chosen model of a cloud provider for each use. */
export const MODEL_KEYS: Record<ProviderId, Partial<Record<ModelUse, keyof Ai["models"]>>> = {
  openai: { live: "openaiLive", file: "openaiFile", text: "openaiText" },
  gemini: { live: "geminiLive", file: "geminiFile", text: "geminiText" },
  anthropic: { text: "claudeText" },
  chatgpt: { text: "chatgptText" },
  qwen: { live: "qwenLive", file: "qwenFile", text: "qwenText" },
  groq: { file: "groqFile", text: "groqText" },
  openrouter: { text: "openrouterText" },
  huggingface: { file: "huggingfaceFile", text: "huggingfaceText" },
  cloudflare: { file: "cloudflareFile", text: "cloudflareText" },
};

/** The selected model for a provider and use; "" when there is none. */
export function modelFor(ai: Ai, provider: string, use: ModelUse): string {
  if (provider === "local") return use === "text" ? "" : ai.localModel;
  const key = MODEL_KEYS[provider as ProviderId]?.[use];
  return key ? ai.models[key] : "";
}

/** The provider selected for a use. */
export function providerFor(ai: Ai, use: ModelUse) {
  return use === "live" ? ai.liveProvider : use === "file" ? ai.fileProvider : ai.enhanceProvider;
}

/** The provider that corrects and translates: the chosen one, or the one that transcribes. */
export function writerOf(s: AppSettings, scope: "voice" | "media"): string {
  return s[scope].writer || (scope === "voice" ? s.ai.liveProvider : s.ai.fileProvider);
}

/**
 * Honest status for a provider: a saved key is not the same as a working connection.
 * `id` is the provider chosen for a task ("" when none is chosen).
 */
export function providerState(providers: ProviderStatus[], id: string): ProviderState {
  if (!id) return { kind: "notSelected", label: "Not set up", tone: "warn" };
  const p = providers.find((x) => x.provider === id);
  if (!p || !p.hasKey) return { kind: "noKey", label: id === "chatgpt" ? "Not signed in" : "No API key", tone: "warn" };
  if (!p.lastTest) return { kind: "untested", label: id === "chatgpt" ? "Signed in · not tested" : "Key saved · not tested", tone: "neutral" };
  if (!p.lastTest.ok) return { kind: "failed", label: "Last test failed", tone: "bad" };
  return { kind: "tested", label: id === "chatgpt" ? "Using ChatGPT plan" : "Connection tested", tone: "good" };
}

/**
 * Status of a provider for one use, including its model and, for voice typing, what live sessions proved.
 * `id` defaults to the provider selected for that use.
 */
export function taskState(providers: ProviderStatus[], local: LocalStatus | null, ai: Ai, use: ModelUse, id: string = providerFor(ai, use)): ProviderState {
  const model = modelFor(ai, id, use);
  if (id === "local") {
    const installed = !!local?.engineInstalled && local.models.some((m) => m.id === model && m.installed);
    return installed
      ? { kind: "ready", label: "Ready · offline", tone: "good" }
      : { kind: "noModel", label: "No speech model downloaded", tone: "warn" };
  }
  const base = providerState(providers, id);
  if (!usable(base)) return base;
  if (!model) return { kind: "noModel", label: "No model chosen", tone: "warn" };
  if (use !== "live") return base;
  const live = providers.find((x) => x.provider === id)?.live;
  if (live?.model === model) {
    if (live.errorAt) return { kind: "failed", label: "Last live session failed", tone: "bad" };
    if (live.speechOkAt) return { kind: "verified", label: "Speech recognised", tone: "good" };
    if (live.sessionOkAt) return { kind: "verified", label: "Live session verified", tone: "good" };
  }
  return base.kind === "tested" ? { ...base, label: "Key tested · live not tested", tone: "neutral" } : base;
}

/** True when the provider can be used: a key exists (an untested key may still work) or the local model is here. */
export function usable(state: ProviderState): boolean {
  return ["untested", "tested", "verified", "ready", "failed"].includes(state.kind);
}

export interface Level {
  label: string;
  done: boolean;
  /** When it was proved; null when not proved or not recorded. */
  at: string | null;
  detail: string;
}

/** The five separate things that can be known about a live provider. None of them implies the next one. */
export function liveLevels(status: ProviderStatus | undefined, model: string, discovery: boolean): Level[] {
  const test = status?.hasKey ? status.lastTest : null;
  const live = status?.hasKey && status.live?.model === model ? status.live : null;
  const listed = !!test?.ok && test.models.some((m) => m.id === model && m.uses.includes("live"));
  return [
    { label: "Key saved", done: !!status?.hasKey, at: null, detail: status?.hasKey ? "In Windows Credential Manager" : "No key yet" },
    {
      label: "Connection verified",
      done: !!test?.ok,
      at: test?.ok ? test.at : null,
      detail: !test ? "Not tested" : test.ok ? "The provider accepted the key" : (test.message ?? "Failed"),
    },
    {
      label: "Live model available",
      done: listed,
      at: listed ? test!.at : null,
      detail: !discovery ? "This provider has no model list to check" : !test?.ok ? "Not checked" : listed ? "In your key's model list" : "Not in your key's model list",
    },
    {
      label: "Live session verified",
      done: !!live?.sessionOkAt,
      at: live?.sessionOkAt ?? null,
      detail: live?.sessionOkAt ? "The server confirmed a session" : "Not tested",
    },
    {
      label: "Speech test completed",
      done: !!live?.speechOkAt,
      at: live?.speechOkAt ?? null,
      detail: live?.speechOkAt ? "A dictation returned text" : "Dictate once to complete this",
    },
  ];
}
