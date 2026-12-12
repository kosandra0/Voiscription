import type { AppSettings } from "./tauri";

let mediaListener: ((e: MediaQueryListEvent) => void) | null = null;

/** Applies appearance settings to the document root (shared by main window and widget). */
export function applyAppearance(a: AppSettings["appearance"]): void {
  const root = document.documentElement;
  const mq = window.matchMedia("(prefers-color-scheme: light)");
  const resolve = () => (a.theme === "system" ? (mq.matches ? "light" : "dark") : a.theme);
  root.dataset.theme = resolve();
  if (mediaListener) mq.removeEventListener("change", mediaListener);
  mediaListener = null;
  if (a.theme === "system") {
    mediaListener = () => (root.dataset.theme = resolve());
    mq.addEventListener("change", mediaListener);
  }
  root.dataset.accent = a.accent;
  root.dataset.density = a.density;
  root.dataset.motion = a.animations ? "on" : "off";
  root.style.setProperty("--radius", `${Math.max(0, Math.min(24, a.cornerRadius))}px`);
  root.style.setProperty("--dur", a.animationSpeed === "slow" ? "260ms" : a.animationSpeed === "fast" ? "90ms" : "160ms");
  root.style.fontSize = `${Math.round(16 * a.fontScale)}px`;
  document.body.style.fontSize = `${(14 * a.fontScale).toFixed(1)}px`;
}
