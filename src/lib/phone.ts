// Android only: keeps the floating dot in the colours of the current theme.
import { api, type DotLook } from "./tauri";

/** A CSS colour variable of the current theme as "#rrggbb". */
function themeColour(name: string): string {
  const probe = document.createElement("span");
  probe.style.color = `var(${name})`;
  probe.style.display = "none";
  document.body.appendChild(probe);
  const rgb = getComputedStyle(probe).color.match(/\d+(\.\d+)?/g) ?? ["245", "169", "196"];
  probe.remove();
  return "#" + rgb.slice(0, 3).map((v) => Math.round(Number(v)).toString(16).padStart(2, "0")).join("");
}

/** Saves the dot's look with the theme's accent colours. */
export async function setDotLook(look: DotLook): Promise<void> {
  await api.phoneSetDotLook(look, themeColour("--accent"), themeColour("--accent-strong"));
}

/** The areas behind the clock and the navigation bar take the theme's background. */
export async function paintBars(light: boolean): Promise<void> {
  await api.phoneSetBars(themeColour("--bg"), light).catch(() => {});
}

/** After a theme change: same look, new colours. */
export async function recolourDot(): Promise<void> {
  try {
    await setDotLook(await api.phoneDotLook());
  } catch {
    // Not on Android, or Android did not answer: the dot keeps its colours.
  }
}
