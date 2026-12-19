// The glass themes. Their colours are in styles.css under the same names.
import type { Accent, Theme } from "./tauri";

export interface ThemeInfo {
  value: Theme;
  label: string;
  /** Whether text is light on dark or dark on light. */
  tone: "dark" | "light";
  /** Three colours for the preview: background, glow, accent. */
  preview: [string, string, string];
}

export const THEMES: ThemeInfo[] = [
  { value: "plum", label: "Plum", tone: "dark", preview: ["#1b0f1a", "#5a2a45", "#f4a9c0"] },
  { value: "dark", label: "Midnight", tone: "dark", preview: ["#12161c", "#2a3341", "#82a6cf"] },
  { value: "lagoon", label: "Lagoon", tone: "dark", preview: ["#0b1d26", "#1c5563", "#7fcfd2"] },
  { value: "dusk", label: "Dusk", tone: "dark", preview: ["#171430", "#4a3a78", "#b9abf2"] },
  { value: "forest", label: "Forest", tone: "dark", preview: ["#0e1c17", "#2a5543", "#9bd2aa"] },
  { value: "rosewood", label: "Rosewood", tone: "dark", preview: ["#211218", "#633046", "#eeadb9"] },
  { value: "ember", label: "Ember", tone: "dark", preview: ["#1e1611", "#69422a", "#f0be85"] },
  { value: "light", label: "Daylight", tone: "light", preview: ["#f2f1ed", "#ffffff", "#3d6896"] },
  { value: "mist", label: "Mist", tone: "light", preview: ["#e2eaf3", "#c3d6f0", "#2f5c92"] },
  { value: "blossom", label: "Blossom", tone: "light", preview: ["#f6e9e8", "#f2c9d2", "#8f3d57"] },
  { value: "aurora", label: "Aurora", tone: "dark", preview: ["#0b1a1c", "#1d5a4f", "#8ee6c4"] },
  { value: "nebula", label: "Nebula", tone: "dark", preview: ["#120f24", "#4b2a6e", "#e0a8f0"] },
  { value: "ocean", label: "Ocean", tone: "dark", preview: ["#08162a", "#16466e", "#8cc8f2"] },
  { value: "graphite", label: "Graphite", tone: "dark", preview: ["#141517", "#34373d", "#c9ced8"] },
  { value: "mint", label: "Mint", tone: "light", preview: ["#e9f4ef", "#c4e6d6", "#2d6b55"] },
  { value: "lavender", label: "Lavender", tone: "light", preview: ["#efebf7", "#d8ccf0", "#5a4592"] },
];

export const ACCENTS: Array<{ value: Accent; label: string; color: string | null }> = [
  { value: "theme", label: "From the theme", color: null },
  { value: "slate", label: "Calm blue", color: "#82a6cf" },
  { value: "sage", label: "Sage", color: "#86b897" },
  { value: "amber", label: "Amber", color: "#d6aa60" },
  { value: "rose", label: "Rose", color: "#cf919b" },
  { value: "violet", label: "Violet", color: "#a69ad6" },
];

export function toneOf(theme: string): "dark" | "light" {
  return THEMES.find((t) => t.value === theme)?.tone ?? "dark";
}
