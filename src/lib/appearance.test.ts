import { afterEach, describe, expect, it, vi } from "vitest";
import { applyAppearance } from "./appearance";
import type { AppSettings } from "./tauri";
import { THEMES } from "./themes";

// A minimal stand-in for the DOM pieces applyAppearance touches (the test environment has no browser).
function fakeDom(prefersLight: boolean) {
  const vars: Record<string, string> = {};
  const listeners = new Set<() => void>();
  const mq = {
    matches: prefersLight,
    addEventListener: (_: string, f: () => void) => listeners.add(f),
    removeEventListener: (_: string, f: () => void) => listeners.delete(f),
  };
  const root = { dataset: {} as Record<string, string>, style: { fontSize: "", setProperty: (k: string, v: string) => (vars[k] = v) } };
  vi.stubGlobal("document", { documentElement: root, body: { style: { fontSize: "" } } });
  vi.stubGlobal("window", { matchMedia: () => mq });
  return { root, vars, mq, listeners };
}

const base: AppSettings["appearance"] = {
  theme: "dark",
  accent: "slate",
  cornerRadius: 10,
  windowRadius: 10,
  titleBar: "windows",
  sidebarCollapsed: false,
  density: "comfortable",
  fontScale: 1,
  fontFamily: "segoe",
  animations: true,
  animationSpeed: "normal",
} as AppSettings["appearance"];

afterEach(() => vi.unstubAllGlobals());

describe("appearance", () => {
  it("clamps the corner radius to 0–24 px", () => {
    const d = fakeDom(false);
    applyAppearance({ ...base, cornerRadius: 0 });
    expect(d.vars["--radius"]).toBe("0px");
    applyAppearance({ ...base, cornerRadius: 24 });
    expect(d.vars["--radius"]).toBe("24px");
    applyAppearance({ ...base, cornerRadius: 99 });
    expect(d.vars["--radius"]).toBe("24px");
    applyAppearance({ ...base, cornerRadius: -5 });
    expect(d.vars["--radius"]).toBe("0px");
  });

  it("rounds the window separately, up to 24 px", () => {
    const d = fakeDom(false);
    applyAppearance({ ...base, cornerRadius: 4, windowRadius: 60 });
    expect(d.vars["--win-radius"]).toBe("24px");
    expect(d.vars["--radius"]).toBe("4px");
  });

  it("knows whether a theme is light or dark", () => {
    const d = fakeDom(false);
    for (const t of THEMES) {
      applyAppearance({ ...base, theme: t.value });
      expect(d.root.dataset).toMatchObject({ theme: t.value, tone: t.tone });
    }
  });

  it("applies theme, accent, density and the animation switch", () => {
    const d = fakeDom(false);
    applyAppearance({ ...base, theme: "light", accent: "violet", density: "compact", animations: false, animationSpeed: "fast" });
    expect(d.root.dataset).toMatchObject({ theme: "light", accent: "violet", density: "compact", motion: "off" });
    expect(d.vars["--dur"]).toBe("90ms");
  });

  it("follows Windows when the theme is 'system', and stops following when changed", () => {
    const d = fakeDom(true);
    applyAppearance({ ...base, theme: "system" });
    expect(d.root.dataset.theme).toBe("light");
    expect(d.root.dataset.tone).toBe("light");
    expect(d.listeners.size).toBe(1);
    d.mq.matches = false;
    d.listeners.forEach((f) => f());
    expect(d.root.dataset.theme).toBe("dark");
    applyAppearance({ ...base, theme: "light" });
    expect(d.listeners.size).toBe(0);
  });
});
