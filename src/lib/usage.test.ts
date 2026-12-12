import { describe, expect, it } from "vitest";
import { bars, niceMax, savedMs, slotBars } from "./usage";

const day = (date: string, words: number) => ({ date, words, ms: words * 500 });
const today = new Date(2026, 11, 12, 9);

describe("statistics", () => {
  it("fills empty days and ends today", () => {
    const b = bars([day("2026-12-07", 5), day("2026-12-12", 9)], 7, today);
    expect(b.map((x) => x.words)).toEqual([0, 5, 0, 0, 0, 0, 9]);
    expect(b[0].date).toBe("2026-12-06");
    expect(b[6].date).toBe("2026-12-12");
  });

  it("puts long periods together without losing words", () => {
    const days = Array.from({ length: 365 }, (_, i) => day(new Date(Date.UTC(2025, 11, 13 + i)).toISOString().slice(0, 10), 1));
    const b = bars(days, 365, today);
    expect(b.length).toBeLessThanOrEqual(60);
    expect(b.reduce((s, x) => s + x.words, 0)).toBe(365);
    const years = bars([day("2022-01-01", 3), day("2026-12-12", 4)], 0, today);
    expect(years.length).toBeLessThanOrEqual(60);
    expect(years.reduce((s, x) => s + x.words, 0)).toBe(7);
  });

  it("names the parts of an hour", () => {
    const b = slotBars([{ at: "2026-12-12T09:35:00", minutes: 5, words: 7, ms: 3000 }]);
    expect(b[0]).toMatchObject({ words: 7, ms: 3000 });
    expect(b[0].time!.short).toContain("35");
    expect(b[0].time!.long).toContain("40");
  });

  it("shows one bar when there is nothing", () => {
    expect(bars([], 0, today)).toHaveLength(1);
  });

  it("chooses round scale tops", () => {
    expect([0, 1, 7, 12, 23, 260, 999].map(niceMax)).toEqual([10, 1, 10, 20, 25, 500, 1000]);
  });

  it("estimates time saved, never below zero", () => {
    expect(savedMs(400, 4 * 60_000)).toBe(6 * 60_000);
    expect(savedMs(10, 60_000)).toBe(0);
  });
});
