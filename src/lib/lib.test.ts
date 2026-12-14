import { formatSpan, joinPhrase, speakersOf } from "./formatting";
import { describe, expect, it } from "vitest";
import { exportFileName, findMatches, formatBytes, formatDuration, hintCodes, jobEstimate, levelToUnit, tailText, wordCount } from "./formatting";
import { acceleratorFromEvent, prettyShortcut } from "./shortcut";
import { place } from "./tooltips";
import { apiKeySchema, settingsSchema } from "./validation";

const ev = (over: Partial<Parameters<typeof acceleratorFromEvent>[0]>) => ({
  key: "a",
  code: "KeyA",
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  ...over,
});

describe("formatting", () => {
  it("formats durations", () => {
    expect(formatDuration(0)).toBe("0:00");
    expect(formatDuration(65_000)).toBe("1:05");
    expect(formatDuration(3_723_000)).toBe("1:02:03");
    expect(formatDuration(null)).toBe("–");
  });
  it("turns heard languages into hints", () => {
    expect(hintCodes(["hi", "en", "bn"])).toBe("hi-IN, en-IN, bn-IN");
    expect(hintCodes(["en", "es"])).toBe("en-US, es-ES");
    expect(hintCodes([])).toBe("");
  });
  it("estimates the time a file still needs", () => {
    const job = { chunksDone: 0, chunksTotal: 1, partStartedAt: 1000, expectedMs: 40_000 };
    expect(jobEstimate(job, 11_000)).toEqual({ fraction: 0.25, text: "About 30 s left" });
    expect(jobEstimate({ ...job, chunksDone: 1, chunksTotal: 2, expectedMs: 200_000 }, 1000)).toEqual({ fraction: 0.5, text: "About 4 min left" });
    // Never finished before it is, and honest when it is late or unknown.
    const late = jobEstimate(job, 90_000);
    expect(late.fraction).toBe(0.95);
    expect(late.text).toContain("longer than usual");
    expect(jobEstimate({ ...job, expectedMs: null }, 5000)).toMatchObject({ fraction: null });
    expect(jobEstimate({ ...job, partStartedAt: null }, 5000)).toEqual({ fraction: null, text: "" });
  });
  it("formats bytes", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(25 * 1024 * 1024)).toBe("25 MB");
  });
  it("counts words and matches", () => {
    expect(wordCount("  hello   big world ")).toBe(3);
    expect(wordCount("")).toBe(0);
    expect(findMatches("Abc abc ABC", "abc")).toEqual([
      [0, 3],
      [4, 7],
      [8, 11],
    ]);
    expect(findMatches("abc", " ")).toEqual([]);
  });
  it("maps levels and file names", () => {
    expect(levelToUnit(0)).toBe(0);
    expect(levelToUnit(1)).toBe(1);
    expect(levelToUnit(0.001)).toBeCloseTo(0, 5);
    expect(exportFileName('Meeting: "Q4" / plan.', "md")).toBe("Meeting_ _Q4_ _ plan.md");
    expect(exportFileName("   ", "txt")).toBe("transcript.txt");
  });
});

describe("widget tail text", () => {
  it("keeps short text and cuts long text at a word", () => {
    expect(tailText("  hello world ", 80)).toBe("hello world");
    expect(tailText("one two three four five", 12)).toBe("…four five");
    expect(tailText("abcdefghijklmnopqrstuvwxyz", 6)).toBe("…vwxyz");
    expect(tailText("anything", 0)).toBe("");
    expect(tailText("x".repeat(500), 80).length).toBe(80);
  });
});

describe("hover labels", () => {
  const view = { width: 1000, height: 600 };
  const tip = { width: 120, height: 30 };
  it("stay inside the window", () => {
    expect(place({ left: 100, top: 100, width: 40, height: 20 }, tip, view)).toEqual({ left: 60, top: 128 });
    expect(place({ left: 980, top: 580, width: 20, height: 20 }, tip, view)).toEqual({ left: 876, top: 542 });
    expect(place({ left: 0, top: 0, width: 20, height: 20 }, tip, view).left).toBe(4);
    // Beside the icons of the narrow sidebar.
    expect(place({ left: 12, top: 100, width: 40, height: 40 }, tip, view, true)).toEqual({ left: 60, top: 105 });
  });
});

describe("shortcut recorder", () => {
  it("lets a key that types nothing stand alone only as the cancel key", () => {
    const esc = ev({ key: "Escape", code: "Escape" });
    expect(acceleratorFromEvent(esc, true)).toBe("Escape");
    expect(acceleratorFromEvent(esc)).toHaveProperty("error");
    expect(acceleratorFromEvent(ev({ key: "a", code: "KeyA" }), true)).toHaveProperty("error");
    expect(acceleratorFromEvent(ev({ key: "x", code: "KeyX", ctrlKey: true, altKey: true }), true)).toBe("Ctrl+Alt+X");
  });

  it("builds accelerators", () => {
    expect(acceleratorFromEvent(ev({ key: " ", code: "Space", ctrlKey: true, shiftKey: true }))).toBe("Ctrl+Shift+Space");
    expect(acceleratorFromEvent(ev({ key: "v", code: "KeyV", ctrlKey: true, shiftKey: true }))).toBe("Ctrl+Shift+V");
    expect(acceleratorFromEvent(ev({ key: "F9", code: "F9" }))).toBe("F9");
    expect(acceleratorFromEvent(ev({ key: "Control", code: "ControlLeft", ctrlKey: true }))).toBeNull();
  });
  it("takes the keys of the number pad and media keys", () => {
    const dot = acceleratorFromEvent(ev({ key: ".", code: "NumpadDecimal", altKey: true }));
    expect(dot).toBe("Alt+NumpadDecimal");
    expect(prettyShortcut(dot as string)).toEqual(["Alt", "Num ."]);
    expect(prettyShortcut("Ctrl+Numpad7")).toEqual(["Ctrl", "Num 7"]);
    expect(acceleratorFromEvent(ev({ key: "+", code: "NumpadAdd", ctrlKey: true }))).toBe("Ctrl+NumpadAdd");
    expect(acceleratorFromEvent(ev({ key: ".", code: "NumpadDecimal" }))).toHaveProperty("error");
    expect(acceleratorFromEvent(ev({ key: "MediaPlayPause", code: "MediaPlayPause" }))).toBe("MediaPlayPause");
  });
  it("rejects unusable combinations", () => {
    expect(acceleratorFromEvent(ev({}))).toHaveProperty("error");
    expect(acceleratorFromEvent(ev({ shiftKey: true }))).toHaveProperty("error");
  });
});

describe("guide", async () => {
  const { GUIDE, searchGuide, topicText } = await import("./guide");
  const topics = GUIDE.flatMap((s) => s.topics);
  it("explains every part and uses only known shortcut names", () => {
    expect(new Set(GUIDE.map((s) => s.id)).size).toBe(GUIDE.length);
    for (const t of topics) {
      expect(t.text || t.steps || t.points, t.title).toBeTruthy();
      for (const name of topicText(t).match(/\{\w+\}/g) ?? []) expect(["{toggle}", "{talk}", "{widget}", "{cancel}"]).toContain(name);
    }
    const pages = new Set(topics.map((t) => t.go?.page));
    for (const page of ["voice", "studio", "files", "library", "enhance", "statistics", "providers", "settings"] as const) expect(pages).toContain(page);
  });
  it("finds topics by any of their words", () => {
    expect(searchGuide("")).toBe(GUIDE);
    expect(searchGuide("quota").flatMap((s) => s.topics.map((t) => t.title))).toEqual(["A file stops with a limit or quota message"]);
    expect(searchGuide("library").find((s) => s.id === "library")?.topics.length).toBe(GUIDE.find((s) => s.id === "library")?.topics.length);
    expect(searchGuide("xyzzy")).toEqual([]);
  });
});

describe("no internet connection", async () => {
  const { offlineMessage } = await import("./connection");
  type Args = Parameters<typeof offlineMessage>;
  const ai = (live: string, file: string) => ({ liveProvider: live, fileProvider: file }) as Args[0];
  const local = (installed: boolean) => ({ engineInstalled: true, models: [{ id: "en", installed }] }) as unknown as Args[1];
  it("says what cannot work and offers the offline model only if there is one", () => {
    const m = offlineMessage(ai("gemini", "gemini"), local(true));
    expect(m.canSwitch).toBe(true);
    expect(m.text).toContain("voice typing and transcribing files");
    expect(offlineMessage(ai("gemini", "local"), local(false))).toMatchObject({ canSwitch: false, text: expect.stringContaining("download a speech model") });
    expect(offlineMessage(ai("local", "local"), local(true))).toMatchObject({ canSwitch: false, text: expect.stringContaining("go on with your offline") });
    expect(offlineMessage(ai("gemini", "gemini"), null).canSwitch).toBe(false);
  });
});

describe("who corrects and translates", async () => {
  const { writerOf } = await import("./providerState");
  it("is the provider that transcribes unless another one is chosen", () => {
    const s = { ai: { liveProvider: "gemini", fileProvider: "local" }, voice: { writer: "" }, media: { writer: "chatgpt" } } as unknown as Parameters<typeof writerOf>[0];
    expect([writerOf(s, "voice"), writerOf(s, "media")]).toEqual(["gemini", "chatgpt"]);
    s.media.writer = "";
    expect(writerOf(s, "media")).toBe("local");
  });
});

describe("validation", () => {
  it("validates api keys", () => {
    expect(apiKeySchema.safeParse("short").success).toBe(false);
    expect(apiKeySchema.safeParse("sk-has space in it 1234567").success).toBe(false);
    expect(apiKeySchema.safeParse("sk-0123456789abcdefghij").success).toBe(true);
  });
  it("bounds corner radius", () => {
    const base = { cornerRadius: 30, fontScale: 1 };
    expect(settingsSchema.shape.appearance.safeParse({ ...base }).success).toBe(false);
    expect(settingsSchema.shape.appearance.safeParse({ ...base, cornerRadius: 24 }).success).toBe(true);
  });
});

describe("provider state", async () => {
  const { providerState, usable } = await import("./providerState");
  const rec = (ok: boolean) => ({ ok, at: "2026-12-11T00:00:00Z", message: ok ? null : "rejected", models: [] });
  it("never calls a saved key a tested connection", () => {
    expect(providerState([], "").kind).toBe("notSelected");
    expect(providerState([{ provider: "openai", hasKey: false, lastTest: null, live: null }], "openai").kind).toBe("noKey");
    const untested = providerState([{ provider: "openai", hasKey: true, lastTest: null, live: null }], "openai");
    expect(untested.kind).toBe("untested");
    expect(untested.label).toBe("Key saved · not tested");
    expect(providerState([{ provider: "openai", hasKey: true, lastTest: rec(true), live: null }], "openai").kind).toBe("tested");
    expect(providerState([{ provider: "gemini", hasKey: true, lastTest: rec(false), live: null }], "gemini").tone).toBe("bad");
  });
  it("treats any saved key as usable", () => {
    expect(usable(providerState([{ provider: "openai", hasKey: true, lastTest: null, live: null }], "openai"))).toBe(true);
    expect(usable(providerState([{ provider: "openai", hasKey: false, lastTest: null, live: null }], "openai"))).toBe(false);
  });
});

describe("phrases, spans and speakers", () => {
  it("continues a sentence that was closed too early", () => {
    expect(joinPhrase("", "Hello.", false)).toBe("Hello.");
    expect(joinPhrase("Hello.", "Bye.", false)).toBe("Hello. Bye.");
    expect(joinPhrase("I bought apples.", "and pears.", true)).toBe("I bought apples and pears.");
    expect(joinPhrase("I bought apples.", ", which were cheap.", true)).toBe("I bought apples, which were cheap.");
    expect(joinPhrase("मैं घर गया।", "और सो गया।", true)).toBe("मैं घर गया और सो गया।");
    expect(joinPhrase("Well...", "yes.", true)).toBe("Well... yes.");
  });

  it("writes spans of time", () => {
    expect([4_000, 12 * 60_000, 125 * 60_000, 120 * 60_000].map(formatSpan)).toEqual(["4 s", "12 min", "2 h 5 min", "2 h"]);
  });

  it("finds speakers only when every paragraph has one", () => {
    expect(speakersOf("Speaker 1: Hi.\n\nSpeaker 2: Hello.\n\nSpeaker 1: So.")).toEqual(["Speaker 1", "Speaker 2"]);
    expect(speakersOf("Note: buy milk.")).toEqual([]);
    expect(speakersOf("Speaker 1: Hi.\n\nNo name here.")).toEqual([]);
  });
});

describe("fonts and learned languages", () => {
  it("offers eleven fonts including the default, and falls back to it", async () => {
    const { FONTS, fontOf } = await import("./fonts");
    expect(FONTS).toHaveLength(11);
    expect(new Set(FONTS.map((f) => f.id)).size).toBe(11);
    expect(fontOf("georgia").name).toBe("Georgia");
    expect(fontOf("comic")).toBe(FONTS[0]);
    expect(fontOf(undefined)).toBe(FONTS[0]);
    // Hindi must stay readable in every font.
    expect(FONTS.every((f) => f.text.includes("Nirmala UI"))).toBe(true);
  });

  it("shows only languages heard in three sessions and a tenth of all", async () => {
    const { usualLanguages } = await import("./learned");
    const list = [
      { value: "en", count: 74 },
      { value: "hi", count: 19 },
      { value: "bn", count: 3 },
      { value: "ur", count: 2 },
      { value: "si", count: 1 },
      { value: "hy", count: 1, hidden: true },
    ];
    expect(usualLanguages(list).map((l) => l.value)).toEqual(["en", "hi"]);
  });
});
