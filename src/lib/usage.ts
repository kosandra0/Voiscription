// Pure helpers for the Statistics page (unit tested).
import type { UsageDay, UsageSlot } from "./tauri";

/** Typing speed used for "time saved": an average typist on a keyboard. */
export const TYPING_WPM = 40;

export interface Bar {
  /** First day of the bar, YYYY-MM-DD. */
  date: string;
  /** Number of days in the bar. */
  days: number;
  words: number;
  ms: number;
  /** For parts of a day: the time under the bar and the whole span, e.g. "09:35" and "09:35 to 09:40". */
  time?: { short: string; long: string };
}

const clock = (d: Date) => d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });

/** Bars for the last hour or today. */
export function slotBars(slots: UsageSlot[]): Bar[] {
  return slots.map((s) => {
    const from = new Date(s.at);
    const short = clock(from);
    return { date: s.at, days: 0, words: s.words, ms: s.ms, time: { short, long: `${short} to ${clock(new Date(from.getTime() + s.minutes * 60_000))}` } };
  });
}

const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
const parse = (s: string) => new Date(`${s}T12:00:00`);
const DAY = 86_400_000;

/** One bar per day, with empty days filled in. Long periods are put together by the week or month, at most 60 bars. */
export function bars(days: UsageDay[], range: number, today = new Date()): Bar[] {
  const end = parse(iso(today));
  const first = range > 0 ? new Date(end.getTime() - (range - 1) * DAY) : days.length ? parse(days[0].date) : end;
  const total = Math.max(1, Math.round((end.getTime() - first.getTime()) / DAY) + 1);
  const step = total <= 60 ? 1 : total <= 60 * 7 ? 7 : Math.ceil(total / 60);
  const count = Math.ceil(total / step);
  // Whole steps, counted back from today.
  const start = end.getTime() - (count * step - 1) * DAY;
  const out: Bar[] = Array.from({ length: count }, (_, i) => ({ date: iso(new Date(start + i * step * DAY)), days: step, words: 0, ms: 0 }));
  for (const d of days) {
    const i = Math.floor(Math.round((parse(d.date).getTime() - start) / DAY) / step);
    if (out[i]) {
      out[i].words += d.words;
      out[i].ms += d.ms;
    }
  }
  return out;
}

/** A round number at or above `max` for the top of the scale. */
export function niceMax(max: number): number {
  if (max <= 0) return 10;
  const p = 10 ** Math.floor(Math.log10(max));
  return [1, 2, 2.5, 5, 10].map((m) => m * p).find((v) => v >= max) ?? 10 * p;
}

/** Time saved against typing the same words, in ms; never negative. */
export function savedMs(words: number, ms: number): number {
  return Math.max(0, (words / TYPING_WPM) * 60_000 - ms);
}
