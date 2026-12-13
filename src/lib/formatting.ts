// Pure formatting helpers (unit tested).

export function formatDuration(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return "–";
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return "–";
  const units = ["B", "KB", "MB", "GB"];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${i === 0 ? v : v.toFixed(v >= 10 ? 0 : 1)} ${units[i]}`;
}

export function formatDate(iso: string, now: Date = new Date()): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const sameDay = d.toDateString() === now.toDateString();
  const time = d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  if (sameDay) return `Today ${time}`;
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return `Yesterday ${time}`;
  return `${d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" })} ${time}`;
}

/** A calendar day such as "12 December 2026" from "2026-12-12". */
export function formatDay(day: string): string {
  const d = new Date(`${day}T00:00:00`);
  return Number.isNaN(d.getTime()) ? day : d.toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" });
}

/** Adds a confirmed phrase. `goesOn`: it continues the last sentence, so the full stop typed too early goes. */
export function joinPhrase(text: string, next: string, goesOn: boolean): string {
  const before = goesOn ? text.replace(/(?<!\.)[.।۔。]$/, "") : text;
  return before && !/^[,.;:!?।、，。)]/.test(next) ? `${before} ${next}` : before + next;
}

/** "2 h 5 min", "12 min" or "40 s". */
export function formatSpan(ms: number): string {
  const min = Math.round(ms / 60_000);
  if (min < 1) return `${Math.round(ms / 1000)} s`;
  if (min < 60) return `${min} min`;
  return min % 60 ? `${Math.floor(min / 60)} h ${min % 60} min` : `${min / 60} h`;
}

/** Names at the start of a paragraph, as in "Speaker 1: …", when at least two people speak. */
export function speakersOf(text: string): string[] {
  const names: string[] = [];
  for (const line of text.split(/\n{2,}/)) {
    const name = /^([^\n:]{1,40}):\s/.exec(line)?.[1];
    if (!name) return [];
    if (!names.includes(name)) names.push(name);
  }
  return names.length > 1 ? names : [];
}

export function wordCount(text: string): number {
  const t = text.trim();
  return t ? t.split(/\s+/).length : 0;
}

/** "hi" → "Hindi". */
/** Stored like a translation: the original words in English letters. */
export const LATIN = "latin";

export function languageName(code: string): string {
  if (code === "bn") return "Bengali";
  if (code === LATIN) return "English letters";
  try {
    return new Intl.DisplayNames(["en"], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

const INDIAN = ["hi", "bn", "or", "mr", "ta", "te", "gu", "pa", "kn", "ml", "as", "ur"];
const REGION: Record<string, string> = { es: "es-ES", fr: "fr-FR", de: "de-DE", it: "it-IT", pt: "pt-BR", ru: "ru-RU", ja: "ja-JP", ko: "ko-KR", id: "id-ID", tr: "tr-TR", vi: "vi-VN", nl: "nl-NL", pl: "pl-PL" };

/** Detected languages as hints for the recogniser: ["hi", "en"] → "hi-IN, en-IN". */
export function hintCodes(codes: string[]): string {
  const indian = codes.some((c) => INDIAN.includes(c));
  return codes.map((c) => (INDIAN.includes(c) ? `${c}-IN` : c === "en" ? (indian ? "en-IN" : "en-US") : (REGION[c] ?? c))).join(", ");
}

/** Progress of a file being transcribed: measured parts plus an estimate for the running one. */
export function jobEstimate(
  job: { chunksDone: number; chunksTotal: number; partStartedAt: number | null; expectedMs: number | null },
  now: number,
): { fraction: number | null; text: string } {
  const done = job.chunksTotal > 0 ? job.chunksDone / job.chunksTotal : 0;
  if (job.partStartedAt == null) return { fraction: done || null, text: "" };
  const elapsed = Math.max(0, now - job.partStartedAt);
  if (!job.expectedMs) return { fraction: done || null, text: `${formatDuration(elapsed)} so far; the time left is not known until this model has finished one part` };
  const left = job.expectedMs - elapsed;
  const fraction = done + (1 - done) * Math.min(0.95, elapsed / job.expectedMs);
  if (left <= 0) return { fraction, text: `Taking longer than usual (${formatDuration(elapsed)})` };
  return { fraction, text: left < 60_000 ? `About ${Math.max(5, Math.ceil(left / 5000) * 5)} s left` : `About ${Math.ceil(left / 60_000)} min left` };
}

export const PROVIDER_NAMES: Record<string, string> = {
  openai: "OpenAI",
  gemini: "Google Gemini",
  anthropic: "Anthropic Claude",
  chatgpt: "ChatGPT plan",
  groq: "Groq",
  openrouter: "OpenRouter",
  huggingface: "Hugging Face",
  cloudflare: "Cloudflare Workers AI",
  qwen: "Qwen Cloud",
  local: "On this PC (Vosk)",
};

export function providerName(id: string): string {
  return PROVIDER_NAMES[id] ?? (id || "Not set");
}

export const SOURCE_LABELS: Record<string, string> = {
  dictation: "Dictation",
  recording: "Recording",
  file: "Imported file",
};

/** Level meter scale: maps linear RMS (0..1) to 0..1 using a -60 dBFS floor. */
export function levelToUnit(rms: number): number {
  if (!(rms > 0)) return 0;
  const db = 20 * Math.log10(rms);
  return Math.min(1, Math.max(0, (db + 60) / 60));
}

/** Suggests an export file name from a transcript title. */
export function exportFileName(title: string, ext: string): string {
  const stem = title.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_").trim().replace(/\.+$/, "").slice(0, 80) || "transcript";
  return `${stem}.${ext}`;
}

/** Finds all match ranges of `query` in `text` (case-insensitive). */
export function findMatches(text: string, query: string): Array<[number, number]> {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const hay = text.toLowerCase();
  const out: Array<[number, number]> = [];
  let i = hay.indexOf(q);
  while (i !== -1 && out.length < 1000) {
    out.push([i, i + q.length]);
    i = hay.indexOf(q, i + q.length);
  }
  return out;
}

/** The last `max` characters of `s`, starting at a word boundary and marked with "…" when cut. */
export function tailText(s: string, max: number): string {
  const t = s.trim();
  if (t.length <= max) return t;
  if (max <= 1) return "";
  const cut = t.slice(t.length - (max - 1));
  const space = cut.indexOf(" ");
  const start = space >= 0 && space < cut.length - 1 && space < 20 ? cut.slice(space + 1) : cut;
  return `…${start}`;
}
