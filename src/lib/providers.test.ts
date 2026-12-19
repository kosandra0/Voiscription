import { describe, expect, it } from "vitest";
import type { AppSettings, LocalStatus, ProviderStatus, RegistryModel, RegistryProvider } from "./tauri";
import { buildModels, filterProviders, firstChoice, isStale, searchModels, type Filter } from "./catalogue";
import { liveLevels, modelFor, taskState, usable } from "./providerState";
import { stateHint, stateTitle } from "./live";
import { RELEASES } from "./changelog";
import { bodyModelIdSchema, modelIdSchema } from "./validation";
import pkg from "../../package.json";

const model = (id: string, useFor: RegistryModel["useFor"]): RegistryModel => ({ id, name: `Name of ${id}`, useFor, streaming: "true", pricing: "freeTier", languages: null, timestamps: false, note: "" });
const provider = (over: Partial<RegistryProvider>): RegistryProvider => ({
  id: "gemini", name: "Google Gemini", summary: "", integration: "available", auth: "apiKey", capabilities: ["liveTranscription", "fileTranscription"],
  pricing: "freeTier", pricingNote: "", checked: "2026-12-12", dataNote: "", setup: "", multilingual: true, discovery: true, testNote: "", regions: [],
  keyUrl: null, docsUrl: "https://x", pricingUrl: null, termsUrl: null, privacyUrl: null, models: [], ...over,
});
const status = (over: Partial<ProviderStatus>): ProviderStatus => ({ provider: "gemini", hasKey: true, lastTest: null, live: null, ...over });
const test = (models: Array<[string, Array<"live" | "file" | "text">]>) => ({ ok: true, at: "2026-12-12T00:00:00Z", message: null, models: models.map(([id, uses]) => ({ id, uses, free: false })) });
const local = (installed: boolean): LocalStatus => ({
  engineInstalled: installed, engineVersion: "", engineDownloadBytes: 1, folder: "", installing: null,
  models: [{ id: "m", name: "English", language: "English", languageCode: "en", quality: "", measured: "", downloadBytes: 1, diskBytes: 1, installed, loaded: false }],
});
const ai = (over: Partial<AppSettings["ai"]>) => ({ liveProvider: "gemini", fileProvider: "", enhanceProvider: "", localModel: "", models: { geminiLive: "g-live" }, ...over }) as unknown as AppSettings["ai"];

describe("provider filters", () => {
  const all = [
    provider({ id: "local", name: "Local", auth: "none", pricing: "freeLocal", multilingual: false }),
    provider({ models: [model("g-live", "live")] }),
    provider({ id: "openai", name: "OpenAI", pricing: "paid" }),
    provider({ id: "qwen", name: "Qwen", pricing: "freeTrial" }),
    provider({ id: "cloudflare", name: "Cloudflare", integration: "notIntegrated", pricing: "unknown" }),
  ];
  const ids = (view: "all" | "free" | "connected", query = "", filters: Filter[] = [], l = local(false)) =>
    filterProviders(all, { view, query, filters: new Set(filters), providers: [status({})], local: l }).map((p) => p.id);

  it("does not call a trial free, and hides providers without an adapter once filtered", () => {
    expect(ids("all")).toEqual(["local", "gemini", "openai", "qwen", "cloudflare"]);
    expect(ids("free")).toEqual(["local", "gemini"]);
    expect(ids("all", "", ["file"])).not.toContain("cloudflare");
  });
  it("combines filters, search and connection", () => {
    expect(ids("connected")).toEqual(["gemini"]);
    expect(ids("connected", "", [], local(true))).toEqual(["local", "gemini"]);
    expect(ids("all", "", ["noKey"])).toEqual(["local"]);
    expect(ids("all", "g-live")).toEqual(["gemini"]);
    expect(ids("all", "", ["noKey", "multilingual"])).toEqual([]);
  });
});

describe("model picker list", () => {
  const p = provider({ models: [model("g-live", "live"), model("g-gone", "live")] });
  it("offers curated live models only when the key's list has them", () => {
    const { rows, other } = buildModels(p, test([["g-live", ["live"]], ["g-new-live", ["live"]], ["mystery", []], ["g-file", ["file"]]]), "live");
    expect(rows.map((r) => [r.id, r.status])).toEqual([["g-live", "available"], ["g-gone", "unavailable"], ["g-new-live", "unavailable"]]);
    expect(other).toEqual(["mystery"]);
  });
  it("marks models as unchecked before a test", () => {
    expect(buildModels(p, null, "live").rows.every((r) => r.status === "unchecked")).toBe(true);
    expect(buildModels(p, test([["g-file", ["file"]]]), "file").rows.map((r) => r.status)).toEqual(["available"]);
  });
  it("searches names and IDs, and knows when a list is old", () => {
    expect(searchModels(buildModels(p, null, "live").rows, "GONE").map((r) => r.id)).toEqual(["g-gone"]);
    const now = new Date("2026-12-12T00:00:00Z");
    expect(isStale("2026-12-06T00:00:00Z", now)).toBe(false);
    expect(isStale("2026-12-04T00:00:00Z", now)).toBe(true);
    expect(isStale("nonsense", now)).toBe(true);
  });
  it("allows a slash only where the model is not part of the address", () => {
    expect(modelIdSchema.safeParse("openai/gpt-oss-20b").success).toBe(false);
    expect(bodyModelIdSchema.safeParse("openai/gpt-oss-20b").success).toBe(true);
    expect(bodyModelIdSchema.safeParse("a b").success).toBe(false);
  });
});

describe("task status", () => {
  const live = { model: "g-live", sessionOkAt: "2026-12-12T01:00:00Z", speechOkAt: null, errorAt: null, error: null };
  it("needs a downloaded model for offline use, and no key", () => {
    expect(usable(taskState([], local(false), ai({ liveProvider: "local", localModel: "m" }), "live"))).toBe(false);
    expect(taskState([], local(true), ai({ liveProvider: "local", localModel: "m" }), "live").label).toContain("offline");
  });
  it("does not let a tested key stand for a live session", () => {
    const tested = status({ lastTest: test([["g-live", ["live"]]]) });
    expect(taskState([tested], null, ai({}), "live").label).toBe("Key tested · live not tested");
    expect(taskState([{ ...tested, live }], null, ai({}), "live").label).toBe("Live session verified");
    expect(taskState([{ ...tested, live: { ...live, model: "other" } }], null, ai({}), "live").kind).toBe("tested");
    expect(taskState([{ ...tested, live: { ...live, errorAt: "x", error: "no" } }], null, ai({}), "live").kind).toBe("failed");
  });
  it("reports a missing model", () => {
    expect(taskState([status({})], null, ai({ models: { geminiLive: "" } as never }), "live").kind).toBe("noModel");
    expect(modelFor(ai({}), "nobody", "live")).toBe("");
  });
  it("keeps the five levels separate", () => {
    const done = (s: ProviderStatus | undefined) => liveLevels(s, "g-live", true).map((l) => l.done);
    expect(done(undefined)).toEqual([false, false, false, false, false]);
    expect(done(status({}))).toEqual([true, false, false, false, false]);
    expect(done(status({ lastTest: test([]) }))).toEqual([true, true, false, false, false]);
    expect(done(status({ live }))).toEqual([true, false, false, true, false]);
  });
});

describe("live session wording", () => {
  const d = (state: string, stage: string, lagMs: number | null = null) => ({ state, stage, provider: "gemini", lagMs }) as never;
  it("says Listening only when audio can be used", () => {
    expect(stateTitle(d("connecting", "awaitingSetupComplete"))).toBe("Connecting to Gemini…");
    expect(stateHint(d("connecting", "awaitingSetupComplete"))).toContain("No audio has been sent");
    expect(stateTitle(d("listening", "streaming"))).toBe("Listening");
    expect(stateTitle(d("listening", "reconnecting"))).toBe("Reconnecting to Gemini…");
    expect(stateHint(d("listening", "streaming", 3200))).toContain("3 s behind");
    expect(stateTitle(null)).toBe("Ready");
  });
});

describe("update log", () => {
  it("starts with this version and runs backwards", () => {
    expect(RELEASES[0].version).toBe(pkg.version);
    const builds = RELEASES.map((r) => r.build);
    expect(builds).toEqual([...builds].sort((a, b) => b - a));
  });
  it("holds no paths, checksums or addresses", () => {
    expect(JSON.stringify(RELEASES)).not.toMatch(/[A-Z]:\\\\|%APPDATA%|https?:|[0-9a-f]{32}|\.md\b/i);
  });
});

describe("the first provider", () => {
  const all = [provider({ id: "local", auth: "none" }), provider({ id: "openai" }), provider({})];
  const none = { liveProvider: "", fileProvider: "", enhanceProvider: "" };
  it("is selected for every task once it is connected, and never replaces a choice", () => {
    const first = firstChoice(all, [status({})], none);
    expect(first?.live).toBe("gemini");
    expect(firstChoice(all, [status({ hasKey: false })], none)).toBeNull();
    expect(firstChoice(all, [status({})], { ...none, fileProvider: "openai" })).toBeNull();
  });
});
