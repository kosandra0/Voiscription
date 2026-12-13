// The menu of the icon beside the clock, in the app's theme. Rust creates the window on the first right click, and shows
// it when this page has drawn the menu and reported its size (see tray.rs). It closes when it loses the focus.
import { StrictMode, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { AppWindow, BookOpenText, Eye, EyeOff, Mic, Power, Settings as SettingsIcon, Square } from "lucide-react";
import { api, on, type AppSettings, type TrayState } from "./lib/tauri";
import { applyAppearance } from "./lib/appearance";
import { prettyShortcut } from "./lib/shortcut";
import { removeContextMenu } from "./lib/tooltips";
import "./styles.css";

removeContextMenu();

function TrayMenu() {
  const [view, setView] = useState<{ settings: AppSettings; state: TrayState; opened: number } | null>(null);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const read = () =>
      Promise.all([api.getSettings(), api.trayState()])
        .then(([settings, state]) => {
          applyAppearance(settings.appearance);
          setView({ settings, state, opened: Date.now() });
        })
        .catch((e) => console.error(e));
    read();
    const un = on<null>("tray-opened", read);
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const el = ref.current;
    if (!view || !el) return;
    el.focus();
    // The margin around it holds the shadow.
    api.trayMenuReady(el.offsetWidth + 24, el.offsetHeight + 24).catch((e) => console.error(e));
  }, [view]);

  if (!view) return null;
  const { active, widget } = view.state;
  const { shortcuts } = view.settings.voice;
  const items = [
    { id: "show", label: "Open Voiscription", icon: AppWindow, keys: "" },
    { id: "toggle", label: active ? "Stop voice typing" : "Start voice typing", icon: active ? Square : Mic, keys: shortcuts.toggle },
    { id: "widget", label: widget ? "Hide the widget" : "Show the widget", icon: widget ? EyeOff : Eye, keys: shortcuts.widget },
    null,
    { id: "guide", label: "Guide", icon: BookOpenText, keys: "" },
    { id: "settings", label: "Settings", icon: SettingsIcon, keys: "" },
    null,
    { id: "quit", label: "Quit", icon: Power, keys: "" },
  ];
  const choose = (action: string) => api.trayAction(action).catch((e) => console.error(e));

  return (
    <div
      className="tray-menu"
      role="menu"
      aria-label="Voiscription"
      tabIndex={-1}
      ref={ref}
      onKeyDown={(e) => {
        const all = [...(ref.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
        const at = all.indexOf(document.activeElement as HTMLElement);
        const to = { ArrowDown: at + 1, ArrowUp: at < 0 ? all.length - 1 : at - 1, Home: 0, End: all.length - 1 }[e.key];
        if (e.key === "Escape") choose("");
        else if (to !== undefined) all[(to + all.length) % all.length]?.focus();
        else return;
        e.preventDefault();
      }}
    >
      {items.map((item, i) =>
        item ? (
          <button key={item.id} type="button" role="menuitem" className={item.id === "quit" ? "danger" : undefined} onClick={() => choose(item.id)}>
            <item.icon size={16} aria-hidden />
            <span>{item.label}</span>
            {item.keys && <small>{prettyShortcut(item.keys).join(" + ")}</small>}
          </button>
        ) : (
          <hr key={i} />
        ),
      )}
    </div>
  );
}

createRoot(document.getElementById("tray-root")!).render(
  <StrictMode>
    <TrayMenu />
  </StrictMode>,
);
