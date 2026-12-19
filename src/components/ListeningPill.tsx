// A floating bar while voice typing or a recording runs, on every page except its own.
import { useEffect, useRef, useState } from "react";
import { AudioLines } from "lucide-react";
import { Pause, Play, Stop as Square } from "./Icon";
import { api, errorMessage } from "../lib/tauri";
import { useStore } from "../store";
import { HERE } from "../lib/platform";

function clock(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function ListeningPill() {
  const page = useStore((s) => s.page);
  const dictation = useStore((s) => s.dictation);
  const paused = useStore((s) => s.dictationPaused);
  const recording = useStore((s) => s.recording);
  const partial = useStore((s) => s.livePartial);
  const liveText = useStore((s) => s.liveText);
  const toast = useStore((s) => s.toast);
  const dictating = !!dictation && ["connecting", "listening", "finishing"].includes(dictation.state);
  const recording_ = !!recording && recording.state !== "idle";
  const active = dictating || recording_;
  const since = useRef(Date.now());
  const [, tick] = useState(0);
  const key = dictating ? dictation!.sessionId : recording_ ? "rec" : "";
  useEffect(() => {
    since.current = Date.now();
  }, [key]);
  useEffect(() => {
    if (!active) return;
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [active]);
  if (!active || page === "voice" || page === "studio") return null;
  const words = `${liveText} ${partial}`.trim().slice(-70);
  const run = async (f: () => Promise<unknown>) => {
    try {
      await f();
    } catch (e) {
      toast("error", errorMessage(e));
    }
  };
  const title = dictating ? (dictation!.state === "connecting" ? "Connecting" : dictation!.state === "finishing" ? "Finishing" : paused ? "Paused" : "Listening") : recording!.state === "paused" ? "Recording paused" : "Recording";
  return (
    <div className="pill" role="status">
      <button type="button" className="pill-stop" aria-label="Stop" title="Stop" onClick={() => run(() => (dictating ? api.stopDictation() : api.stopRecording()))}>
        <Square size={20} fill="currentColor" aria-hidden />
      </button>
      <AudioLines className="pill-wave" size={26} aria-hidden />
      <div className="pill-text">
        <strong>
          {title} · {clock(Date.now() - since.current)}
        </strong>
        <span>{dictating ? (words ? `… ${words}` : "Speak now") : `Saving to ${HERE}`}</span>
      </div>
      {dictating && dictation!.state === "listening" && (
        <button type="button" className="round-btn" aria-label={paused ? "Resume" : "Pause"} title={paused ? "Resume" : "Pause"} onClick={() => run(() => api.pauseDictation(!paused))}>
          {paused ? <Play size={16} aria-hidden /> : <Pause size={16} aria-hidden />}
        </button>
      )}
    </div>
  );
}
