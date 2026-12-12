import { useEffect, useRef, useState } from "react";
import { api } from "../lib/tauri";
import { acceleratorFromEvent } from "../lib/shortcut";
import { useStore } from "../store";
import { Kbd } from "./ui";

/**
 * Click, then press a key combination. Escape cancels, Backspace clears. With `single`, one key such as Escape is enough,
 * and clicking elsewhere cancels.
 * While listening, the app's global shortcuts are paused so the current combination can be pressed without
 * starting dictation; they are re-registered on every exit path (save, cancel, blur, unmount).
 */
export function ShortcutInput({ value, onChange, ariaLabel, single = false }: { value: string; onChange: (v: string) => void; ariaLabel: string; single?: boolean }) {
  const [recording, setRecording] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const suspended = useRef(false);

  const resume = () => {
    if (!suspended.current) return;
    suspended.current = false;
    api
      .registerShortcuts()
      .then((r) => useStore.setState({ shortcutProblems: r.filter((x) => !x.ok) }))
      .catch(() => {});
  };
  const stop = () => {
    setRecording(false);
    resume();
  };
  useEffect(() => resume, []); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="shortcut-input-wrap">
      <button
        type="button"
        className={`shortcut-input ${recording ? "recording" : ""}`}
        aria-label={`${ariaLabel}: ${value || "not set"}. Press Enter to change.`}
        onClick={() => {
          if (recording) return;
          setRecording(true);
          setError(null);
          suspended.current = true;
          api.suspendShortcuts().catch(() => {});
        }}
        onBlur={stop}
        onKeyDown={(e) => {
          if (!recording) return;
          e.preventDefault();
          e.stopPropagation();
          if (e.key === "Escape" && !single) {
            stop();
            return;
          }
          if (e.key === "Backspace" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
            onChange("");
            stop();
            return;
          }
          const r = acceleratorFromEvent(e, single);
          if (r === null) return;
          if (typeof r === "object") {
            setError(r.error);
            return;
          }
          setError(null);
          // The settings save re-registers the new set; resume() then re-applies the same saved set.
          onChange(r);
          stop();
        }}
      >
        {recording ? <span className="muted">{single ? "Press a key…" : "Press keys… (Esc to cancel)"}</span> : <Kbd accel={value} />}
      </button>
      {error && (
        <p className="field-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
