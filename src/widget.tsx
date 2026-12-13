// Floating dictation widget. The window is non-activating (set in Rust), so clicking it does
// not take focus from the app the user is typing into. The window is created lazily, possibly
// after a session has started, so it reads the current state once on mount and then follows events.
import { StrictMode, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { Mic, Pause, Play, Square, X, Maximize2, EyeOff } from "lucide-react";
import {
  api,
  errorMessage,
  EVENTS,
  on,
  onVisible,
  type AppSettings,
  type DictationStatePayload,
  type LevelPayload,
  type NoticePayload,
  type TextPayload,
} from "./lib/tauri";
import { applyAppearance } from "./lib/appearance";
import { formatDuration, joinPhrase, languageName, levelToUnit, providerName, tailText } from "./lib/formatting";
import { NO_WORDS, shortProvider } from "./lib/live";
import { installTooltips, removeContextMenu } from "./lib/tooltips";
import "./styles.css";

installTooltips();
removeContextMenu();

/** Short labels: the head line also shows the time and the provider. */
function label(s: DictationStatePayload | null): string {
  if (s?.stage === "reconnecting") return "Reconnecting";
  if (s?.stage === "loadingModel") return "Loading model";
  return { connecting: "Connecting", listening: "Listening", finishing: "Finishing", idle: "Ready", error: "Problem", cancelled: "Cancelled" }[s?.state ?? "idle"];
}

const ACTIVE = ["connecting", "listening", "finishing"];
/** About two lines of widget text at the default size. */
const WIDGET_CHARS = 80;

function stateHintShort(s: DictationStatePayload | null): string {
  if (s?.state === "connecting") return s.stage === "loadingModel" ? "Loading the speech model…" : `Connecting to ${shortProvider(s.provider)}…`;
  return s?.state === "finishing" ? "Finishing the last words…" : "Speak now…";
}

function Widget() {
  const [state, setState] = useState<DictationStatePayload | null>(null);
  const [text, setText] = useState("");
  const [partial, setPartial] = useState("");
  const [error, setError] = useState<string | null>(null);
  /** A warning about the running session, e.g. that the target app refuses typed text. */
  const [warning, setWarning] = useState<string | null>(null);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [now, setNow] = useState(Date.now());
  const [target, setTarget] = useState("");
  const [cancelTypes, setCancelTypes] = useState(true);
  const [paused, setPaused] = useState(false);
  const [compact, setCompact] = useState(false);
  const levelRef = useRef<HTMLSpanElement>(null);
  const partialId = useRef("");
  const sessionId = useRef("");
  const warningTimer = useRef(0);

  useEffect(() => {
    document.body.classList.add("widget-body");
    let disposed = false;
    const apply = (s: AppSettings) => {
      applyAppearance(s.appearance);
      setTarget(s.voice.translateTo);
      setCancelTypes(s.voice.cancelTypes);
      setCompact(s.voice.widgetCompact);
      // The window has the same size: see widget.rs.
      document.documentElement.style.zoom = String(s.voice.widgetSize / 100);
    };
    api.getSettings().then(apply).catch(() => {});
    // Counts what the events told us, so that an older picture of the session never replaces newer news.
    let news = 0;
    // Catches up with a session that started before this window could listen, or while it was hidden.
    const catchUp = async (tries = 4): Promise<void> => {
      const before = news;
      try {
        const snap = await api.dictationSnapshot();
        if (disposed || !snap.state) return;
        if (news !== before) return tries > 0 ? catchUp(tries - 1) : undefined;
        setState(snap.state);
        sessionId.current = snap.state.sessionId;
        setText(snap.finalText);
        setPartial(snap.partial);
        setStartedAt(snap.startedAtMs);
        setPaused(snap.paused);
        if (snap.state.state === "error") setError(snap.state.error);
      } catch {
        // The next event brings the state.
      }
    };
    const shown = () => {
      if (!document.hidden) void catchUp();
    };
    document.addEventListener("visibilitychange", shown);
    const subs = [
      on<AppSettings>(EVENTS.settings, apply),
      on<DictationStatePayload>(EVENTS.dictation, (p) => {
        news++;
        setState(p);
        // "connecting" is sent once per connection step; only a new session starts over.
        if (p.state === "connecting" && sessionId.current !== p.sessionId) {
          sessionId.current = p.sessionId;
          setText("");
          setPartial("");
          setError(null);
          setWarning(null);
          setStartedAt(null);
          setPaused(false);
        }
        // The clock runs from the moment the provider is ready, not from the button press.
        if (p.state === "listening") setStartedAt((t) => t ?? Date.now());
        if (p.state === "error") setError(p.error);
        if (p.state === "idle" || p.state === "cancelled" || p.state === "error") setPartial("");
      }),
      on<boolean>(EVENTS.dictationPaused, (p) => {
        news++;
        setPaused(p);
      }),
      on<NoticePayload>(EVENTS.notice, (n) => {
        if (n.level !== "warning") return;
        setWarning(n.message);
        window.clearTimeout(warningTimer.current);
        warningTimer.current = window.setTimeout(() => setWarning(null), 7000);
      }),
      onVisible<TextPayload>(EVENTS.partial, (p) => {
        partialId.current = p.itemId;
        setPartial(p.text);
      }),
      on<TextPayload>(EVENTS.final, (p) => {
        news++;
        setText((t) => joinPhrase(t, p.text, p.goesOn).slice(-400));
        // Only clear the partial of the same utterance; a final may trail a newer one.
        if (partialId.current === p.itemId) setPartial("");
      }),
      // Level updates write straight to the DOM: no React re-render per audio frame.
      onVisible<LevelPayload>(EVENTS.level, (p) => {
        if (p.source !== "dictation" || !levelRef.current) return;
        levelRef.current.style.transform = `scaleX(${levelToUnit(p.rms).toFixed(3)})`;
      }),
    ];
    // Only once the events arrive: anything between the picture and the first event would be missed otherwise, such as
    // the change from connecting to listening.
    void Promise.all(subs).then(() => catchUp());
    return () => {
      disposed = true;
      document.removeEventListener("visibilitychange", shown);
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
  const held = active && paused;
  const placeholder = held ? "Paused. Nothing is heard until you go on." : active ? stateHintShort(state) : stateName === "idle" && state?.text === "" ? NO_WORDS : "Press the microphone or your shortcut to start.";

  return (
    <div className={`widget state-${stateName} ${compact ? "compact" : ""}`} role="region" aria-label="Voice typing widget">
      <button
        className={`widget-mic ${active && !held ? "listening" : ""}`}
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
          <span className={`widget-dot ${held ? "paused" : stateName}`} aria-hidden="true" />
          {compact && (error || warning) ? (
            <span className={`widget-note ${error ? "is-error" : ""}`} role="alert" title={error ?? warning ?? undefined}>
              {error ?? warning}
            </span>
          ) : (
            <span className="widget-state">{held ? "Paused" : label(state)}</span>
          )}
          {active && startedAt && <span className="widget-time">{formatDuration(Math.max(0, now - startedAt))}</span>}
          {active && !!state?.lagMs && <span>{Math.round(state.lagMs / 1000)} s behind</span>}
          {active && state?.provider && <span className="widget-provider">{state.provider === "local" ? "On this PC" : target ? `${shortProvider(state.provider)} → ${languageName(target)}` : providerName(state.provider)}</span>}
        </div>
        <div className="widget-level" aria-hidden="true">
          <span ref={levelRef} />
        </div>
        {!compact && <div className={`widget-text ${error ? "is-error" : warning ? "is-long" : ""}`} aria-live="polite" title={error ?? warning ?? undefined}>
          {error ? (
            error
          ) : warning ? (
            <span className="widget-warning">{warning}</span>
          ) : shownText ? (
            <>
              {textShown}
              {partialShown && <span className="partial"> {partialShown}</span>}
            </>
          ) : (
            <span className="widget-placeholder">{placeholder}</span>
          )}
        </div>}
      </div>
      <div className="widget-actions">
        {active && stateName !== "finishing" && (
          <button className="icon-btn" aria-label={held ? "Go on with voice typing" : "Pause voice typing"} title={held ? "Go on" : "Pause: nothing is heard"} onClick={() => api.pauseDictation(!held).catch((e) => setError(errorMessage(e)))}>
            {held ? <Play size={15} /> : <Pause size={15} />}
          </button>
        )}
        <button className="icon-btn" aria-label="Open Voiscription" title="Open Voiscription" onClick={() => api.showMainWindow().catch((e) => setError(errorMessage(e)))}>
          <Maximize2 size={15} />
        </button>
        {active ? (
          <button
            className="icon-btn"
            aria-label="Cancel voice typing"
            title={cancelTypes ? "End now and type what was recognised" : "Cancel: nothing more is typed"}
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
