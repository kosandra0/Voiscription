import { formatSpan, joinPhrase, speakersOf } from "./formatting";
import { describe, expect, it } from "vitest";
import { exportFileName, findMatches, formatBytes, formatDuration, hintCodes, jobEstimate, levelToUnit, tailText, wordCount } from "./formatting";
import { acceleratorFromEvent } from "./shortcut";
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

describe("shortcut recorder", () => {
  it("builds accelerators", () => {
    expect(acceleratorFromEvent(ev({ key: " ", code: "Space", ctrlKey: true, shiftKey: true }))).toBe("Ctrl+Shift+Space");
    expect(acceleratorFromEvent(ev({ key: "v", code: "KeyV", ctrlKey: true, shiftKey: true }))).toBe("Ctrl+Shift+V");
    expect(acceleratorFromEvent(ev({ key: "F9", code: "F9" }))).toBe("F9");
    expect(acceleratorFromEvent(ev({ key: "Control", code: "ControlLeft", ctrlKey: true }))).toBeNull();
  });
  it("rejects unusable combinations", () => {
    expect(acceleratorFromEvent(ev({}))).toHaveProperty("error");
    expect(acceleratorFromEvent(ev({ shiftKey: true }))).toHaveProperty("error");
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
