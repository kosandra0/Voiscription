// Pure helpers behind the AI Providers page: labels, filters and the model picker's list (unit tested).
import type { Capability, LocalStatus, ModelUse, PricingClass, ProviderStatus, ProviderTestRecord, RegistryProvider } from "./tauri";
import { isAndroid } from "./platform";

export const PRICING_LABELS: Record<PricingClass, string> = {
  freeLocal: "Free · local and offline",
  freeTier: "Free cloud tier · API key required",
  freeTrial: "Free trial · account required",
  freeModelRouterKey: "Free models · router key required",
  paid: "Paid · usage-based",
  plan: "Included in your plan",
  unknown: "Unknown · check your account",
};

/** Short form for one model. */
export const MODEL_PRICING_LABELS: Record<PricingClass, string> = {
  freeLocal: "Local",
  freeTier: "Free tier available",
  freeTrial: "Trial, then paid",
  freeModelRouterKey: "Free model",
  paid: "Paid",
  plan: "Included in your plan",
  unknown: "Price not known",
};

export const CAPABILITY_LABELS: Record<Capability, string> = {
  localOfflineTranscription: "Local / offline",
  liveTranscription: "Live voice typing",
  fileTranscription: "Audio / video files",
  textEnhancement: "Text enhancement",
};

export const STREAMING_LABELS = { true: "True streaming", fileOnly: "Whole file only", text: "Text in, text out" } as const;

const USE_CAPABILITY: Record<ModelUse, Capability> = { live: "liveTranscription", file: "fileTranscription", text: "textEnhancement" };

export function supports(p: RegistryProvider, use: ModelUse): boolean {
  return p.integration === "available" && p.capabilities.includes(USE_CAPABILITY[use]);
}

export type View = "all" | "free" | "connected";
export type Filter = "live" | "file" | "text" | "freeTier" | "noKey" | "multilingual";

export const FILTERS: Array<{ id: Filter; label: string }> = [
  { id: "live", label: "Live voice typing" },
  { id: "file", label: "Audio/video files" },
  { id: "text", label: "Text enhancement" },
  { id: "freeTier", label: "Free tier" },
  { id: "noKey", label: "No API key" },
  { id: "multilingual", label: "Multilingual" },
];

const MATCH: Record<Filter, (p: RegistryProvider) => boolean> = {
  live: (p) => supports(p, "live"),
  file: (p) => supports(p, "file"),
  text: (p) => supports(p, "text"),
  freeTier: (p) => p.pricing === "freeTier" || p.pricing === "freeModelRouterKey",
  noKey: (p) => p.auth !== "apiKey",
  multilingual: (p) => p.multilingual,
};

export function isConnected(p: RegistryProvider, providers: ProviderStatus[], local: LocalStatus | null): boolean {
  if (p.auth === "none") return !!local?.engineInstalled && local.models.some((m) => m.installed);
  return providers.some((s) => s.provider === p.id && s.hasKey);
}

/**
 * What to select after the first connection: for each task the connected provider that can do it. Nothing (null) when
 * the user has already selected a provider for any task, so a choice of theirs is never changed.
 */
export function firstChoice(
  registry: RegistryProvider[],
  providers: ProviderStatus[],
  ai: { liveProvider: string; fileProvider: string; enhanceProvider: string },
): { live: string; file: string; text: string } | null {
  if (ai.liveProvider || ai.fileProvider || ai.enhanceProvider) return null;
  const connected = registry.filter((p) => p.auth !== "none" && isConnected(p, providers, null));
  const pick = (use: ModelUse) => connected.find((p) => supports(p, use))?.id ?? "";
  const choice = { live: pick("live"), file: pick("file"), text: pick("text") };
  return choice.live || choice.file || choice.text ? choice : null;
}

/** A trial is not "free": it ends. Providers without an adapter only appear in the unfiltered list. */
export function filterProviders(
  registry: RegistryProvider[],
  opts: { view: View; query: string; filters: ReadonlySet<Filter>; providers: ProviderStatus[]; local: LocalStatus | null },
): RegistryProvider[] {
  const words = opts.query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return registry.filter((p) => {
    // The offline speech engine is a Windows program; the Android app does not have it.
    if (isAndroid && p.auth === "none") return false;
    if (p.integration !== "available" && (opts.view !== "all" || opts.filters.size > 0)) return false;
    if (opts.view === "free" && !["freeLocal", "freeTier", "freeModelRouterKey"].includes(p.pricing)) return false;
    if (opts.view === "connected" && !isConnected(p, opts.providers, opts.local)) return false;
    if (![...opts.filters].every((f) => MATCH[f](p))) return false;
    if (!words.length) return true;
    const listed = opts.providers.find((s) => s.provider === p.id)?.lastTest?.models.map((m) => m.id) ?? [];
    const localModels = p.auth === "none" ? (opts.local?.models.map((m) => `${m.name} ${m.language}`) ?? []) : [];
    const hay = [p.name, p.summary, ...p.models.flatMap((m) => [m.id, m.name]), ...listed, ...localModels].join(" ").toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

export interface ModelRow {
  id: string;
  name: string;
  pricing: PricingClass;
  streaming: keyof typeof STREAMING_LABELS;
  languages: string | null;
  timestamps: boolean;
  note: string;
  /** available: listed by the provider and known to fit; unchecked: not compared with a list; unavailable: not selectable. */
  status: "available" | "unchecked" | "unavailable";
  reason: string;
}

const STREAMING_OF: Record<ModelUse, ModelRow["streaming"]> = { live: "true", file: "fileOnly", text: "text" };

/**
 * Models for one provider and use: the curated ones first, then those the provider listed for this use.
 * `other` holds listed models whose purpose is not known; they are shown, never selectable.
 */
export function buildModels(p: RegistryProvider, test: ProviderTestRecord | null | undefined, use: ModelUse): { rows: ModelRow[]; other: string[] } {
  const listed = test?.ok && p.discovery ? test.models : null;
  const curated = p.models.filter((m) => m.useFor === use);
  const rows: ModelRow[] = curated.map((m) => {
    const found = !listed || listed.some((x) => x.id === m.id);
    return {
      id: m.id,
      name: m.name,
      pricing: m.pricing,
      streaming: m.streaming,
      languages: m.languages,
      timestamps: m.timestamps,
      note: m.note,
      status: !listed ? "unchecked" : found ? "available" : "unavailable",
      reason: !listed
        ? p.discovery
          ? "Test the connection to check it against your key."
          : "This provider has no model list to check against."
        : found
          ? ""
          : "Your key's model list does not include this model.",
    };
  });
  const other: string[] = [];
  for (const m of listed ?? []) {
    if (m.uses.length === 0) other.push(m.id);
    if (!m.uses.includes(use) || curated.some((c) => c.id === m.id)) continue;
    const unverified = use === "live";
    rows.push({
      id: m.id,
      name: m.id,
      pricing: p.pricing === "plan" ? "plan" : m.free ? "freeModelRouterKey" : p.pricing === "freeModelRouterKey" || p.pricing === "paid" ? "paid" : "unknown",
      streaming: STREAMING_OF[use],
      languages: null,
      timestamps: false,
      note: "Listed by the provider. Not tried with this app.",
      status: unverified ? "unavailable" : "available",
      reason: unverified ? "Not checked for live voice typing in this app. Advanced users can enter its ID by hand." : "",
    });
  }
  return { rows, other };
}

export function searchModels(rows: ModelRow[], query: string): ModelRow[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return rows.filter((r) => words.every((w) => `${r.name} ${r.id} ${MODEL_PRICING_LABELS[r.pricing]}`.toLowerCase().includes(w)));
}

/** A model list older than a week should be refreshed. */
export const LIST_MAX_AGE_DAYS = 7;
export function isStale(at: string, now: Date = new Date()): boolean {
  const t = new Date(at).getTime();
  return Number.isNaN(t) || now.getTime() - t > LIST_MAX_AGE_DAYS * 86_400_000;
}
