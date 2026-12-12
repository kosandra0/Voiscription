// Floating dictation widget. The window is non-activating (set in Rust), so clicking it does
// not take focus from the app the user is typing into. The window is created lazily, possibly
// after a session has started, so it reads the current state once on mount and then follows events.
import { StrictMode, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { Mic, Square, X, Maximize2, EyeOff } from "lucide-react";
import {
  api,
  errorMessage,
  EVENTS,
  on,
  type AppSettings,
  type DictationStatePayload,
  type LevelPayload,
  type TextPayload,
} from "./lib/tauri";
import { applyAppearance } from "./lib/appearance";
import { formatDuration, levelToUnit, providerName, tailText } from "./lib/formatting";
import "./styles.css";

const LABELS: Record<string, string> = {
  connecting: "Connecting",
  listening: "Listening",
  finishing: "Finishing",
  idle: "Ready",
  error: "Problem",
  cancelled: "Cancelled",
};

const ACTIVE = ["connecting", "listening", "finishing"];
/** About two lines of widget text at the default size. */
const WIDGET_CHARS = 80;

function Widget() {
  const [state, setState] = useState<DictationStatePayload | null>(null);
  const [text, setText] = useState("");
  const [partial, setPartial] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [now, setNow] = useState(Date.now());
  const levelRef = useRef<HTMLSpanElement>(null);
  const partialId = useRef("");

  useEffect(() => {
    document.body.classList.add("widget-body");
    let disposed = false;
    api.getSettings().then((s) => applyAppearance(s.appearance)).catch(() => {});
    // Catch up with a session that started before this window existed.
    api
      .dictationSnapshot()
      .then((snap) => {
        if (disposed || !snap.state) return;
        setState(snap.state);
        setText(snap.finalText);
        setPartial(snap.partial);
        setStartedAt(snap.startedAtMs);
        if (snap.state.state === "error") setError(snap.state.error);
      })
      .catch(() => {});
    const subs = [
      on<AppSettings>(EVENTS.settings, (s) => applyAppearance(s.appearance)),
      on<DictationStatePayload>(EVENTS.dictation, (p) => {
        setState(p);
        if (p.state === "connecting") {
          setText("");
          setPartial("");
          setError(null);
          setStartedAt(Date.now());
        }
        if (p.state === "error") setError(p.error);
        if (p.state === "idle" || p.state === "cancelled" || p.state === "error") setPartial("");
      }),
      on<TextPayload>(EVENTS.partial, (p) => {
        partialId.current = p.itemId;
        setPartial(p.text);
      }),
      on<TextPayload>(EVENTS.final, (p) => {
        setText((t) => (t ? `${t} ${p.text}` : p.text).slice(-400));
        // Only clear the partial of the same utterance; a final may trail a newer one.
        if (partialId.current === p.itemId) setPartial("");
      }),
      // Level updates write straight to the DOM: no React re-render per audio frame.
      on<LevelPayload>(EVENTS.level, (p) => {
        if (p.source !== "dictation" || !levelRef.current) return;
        levelRef.current.style.transform = `scaleX(${levelToUnit(p.rms).toFixed(3)})`;
      }),
    ];
    return () => {
      disposed = true;
      subs.forEach((s) => s.then((u) => u()));
    };
  }, []);

  const active = !!state && ACTIVE.includes(state.state);

  // A 1 s clock only while a session is active; nothing ticks while idle.
  useEffect(() => {
    if (!active) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [active]);

  useEffect(() => {
    if (!active && levelRef.current) levelRef.current.style.transform = "scaleX(0)";
  }, [active]);

  const stateName = state?.state ?? "idle";
  const shownText = `${text} ${partial}`.trim();
  // Two lines fit: show the newest words, not the oldest.
  const partialShown = tailText(partial, WIDGET_CHARS);
  const textShown = tailText(text, Math.max(0, WIDGET_CHARS - partialShown.length));
  const placeholder = active ? "Speak now…" : "Press the microphone or your shortcut to start.";

  return (
    <div className={`widget state-${stateName}`} role="region" aria-label="Voice typing widget">
      <button
        className={`widget-mic ${active ? "listening" : ""}`}
        aria-label={active ? "Stop voice typing" : "Start voice typing"}
        title={active ? "Stop and type the rest" : "Start voice typing"}
        onClick={async () => {
          try {
            setError(null);
            if (active) await api.stopDictation();
            else await api.startDictation();
          } catch (e) {
            setError(errorMessage(e));
          }
        }}
      >
        {active ? <Square size={16} fill="currentColor" /> : <Mic size={20} />}
      </button>
      <div className="widget-main">
        <div className="widget-head">
          <span className={`widget-dot ${stateName}`} aria-hidden="true" />
          <span className="widget-state">{LABELS[stateName] ?? stateName}</span>
          {active && startedAt && <span className="widget-time">{formatDuration(now - startedAt)}</span>}
          {active && state?.provider && <span className="widget-provider">{providerName(state.provider)}</span>}
        </div>
        <div className="widget-level" aria-hidden="true">
          <span ref={levelRef} />
        </div>
        <div className={`widget-text ${error ? "is-error" : ""}`} aria-live="polite" title={error ?? undefined}>
          {error ? (
            error
          ) : shownText ? (
            <>
              {textShown}
              {partialShown && <span className="partial"> {partialShown}</span>}
            </>
          ) : (
            <span className="widget-placeholder">{placeholder}</span>
          )}
        </div>
      </div>
      <div className="widget-actions">
        <button className="icon-btn" aria-label="Open Voiscrption" title="Open Voiscrption" onClick={() => api.showMainWindow()}>
          <Maximize2 size={15} />
        </button>
        {active ? (
          <button
            className="icon-btn"
            aria-label="Cancel voice typing"
            title="Cancel: nothing more is typed"
            onClick={() => api.cancelDictation().catch((e) => setError(errorMessage(e)))}
          >
            <X size={16} />
          </button>
        ) : (
          <button className="icon-btn" aria-label="Hide widget" title="Hide widget" onClick={() => api.setWidgetVisible(false)}>
            <EyeOff size={15} />
          </button>
        )}
      </div>
    </div>
  );
}

createRoot(document.getElementById("widget-root")!).render(
  <StrictMode>
    <Widget />
  </StrictMode>,
);
