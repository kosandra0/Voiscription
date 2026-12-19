// The window itself: its rounded outline and, unless the title bar of Windows is used, the buttons to minimise, maximise
// and close it.
import { useEffect, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { TitleBar } from "../lib/tauri";
import { isAndroid } from "../lib/platform";

const ICONS = {
  minimize: <path d="M2 6h8" />,
  maximize: <rect x="2.5" y="2.5" width="7" height="7" rx="1" />,
  restore: <path d="M4.2 4.2V2.5h5.3v5.3H7.8M2.5 4.2h5.3v5.3H2.5z" />,
  close: <path d="m2.8 2.8 6.4 6.4m0-6.4L2.8 9.2" />,
};

function Buttons({ style, maximized }: { style: TitleBar; maximized: boolean }) {
  const win = getCurrentWindow();
  const all = [
    { id: "minimize", label: "Minimise", icon: ICONS.minimize, run: () => win.minimize() },
    { id: "maximize", label: maximized ? "Restore" : "Maximise", icon: maximized ? ICONS.restore : ICONS.maximize, run: () => win.toggleMaximize() },
    { id: "close", label: "Close", icon: ICONS.close, run: () => win.close() },
  ];
  // Traffic lights are on the left, and the red one comes first.
  const list = style === "traffic" ? [all[2], all[0], all[1]] : all;
  return (
    <div className="win-buttons">
      {list.map((b) => (
        <button key={b.id} type="button" className={`win-btn win-${b.id}`} aria-label={b.label} title={b.label} onClick={() => void b.run()}>
          <svg viewBox="0 0 12 12" width="12" height="12" aria-hidden>
            {b.icon}
          </svg>
        </button>
      ))}
    </div>
  );
}

export function WindowFrame({ titleBar, children }: { titleBar: TitleBar; children: ReactNode }) {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    if (isAndroid) return;
    const win = getCurrentWindow();
    const check = () => win.isMaximized().then(setMaximized).catch(() => {});
    check();
    const un = win.onResized(check);
    return () => {
      un.then((f) => f());
    };
  }, []);
  // A phone has no window to move, resize or close: Android draws its own bars.
  const own = titleBar !== "system" && !isAndroid;
  return (
    <div className="frame" data-own={own || undefined} data-maximized={maximized || undefined}>
      {own && (
        <header className={`titlebar titlebar-${titleBar}`} data-tauri-drag-region>
          <Buttons style={titleBar} maximized={maximized} />
        </header>
      )}
      <div className="frame-body">{children}</div>
    </div>
  );
}
