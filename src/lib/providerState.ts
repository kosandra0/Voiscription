import type { ProviderStatus } from "./tauri";

export type ProviderStateKind = "notSelected" | "noKey" | "untested" | "tested" | "failed";

export interface ProviderState {
  kind: ProviderStateKind;
  label: string;
  tone: "neutral" | "good" | "warn" | "bad";
}

/**
 * Honest status for a provider: a saved key is not the same as a working connection.
 * `id` is the provider chosen for a task ("" when none is chosen).
 */
export function providerState(providers: ProviderStatus[], id: string): ProviderState {
  if (!id) return { kind: "notSelected", label: "Not set up", tone: "warn" };
  const p = providers.find((x) => x.provider === id);
  if (!p || !p.hasKey) return { kind: "noKey", label: "No API key", tone: "warn" };
  if (!p.lastTest) return { kind: "untested", label: "Key saved · not tested", tone: "neutral" };
  if (!p.lastTest.ok) return { kind: "failed", label: "Last test failed", tone: "bad" };
  return { kind: "tested", label: "Connection tested", tone: "good" };
}

/** True when the provider can be used: a key exists (an untested key may still work). */
export function usable(state: ProviderState): boolean {
  return state.kind === "untested" || state.kind === "tested" || state.kind === "failed";
}
