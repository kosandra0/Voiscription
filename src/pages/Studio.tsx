import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { AudioPlayer } from "../components/AudioPlayer";
import { save } from "@tauri-apps/plugin-dialog";
import { ask } from "../lib/ask";
import { AudioLines, BookText, Circle, Download, FileText, FolderOpen, Mic, Pencil, Star, Trash2, X } from "lucide-react";
import { Pause, Play, Search, Stop as Square } from "../components/Icon";
import { api, errorMessage, type Recording } from "../lib/tauri";
import { useInputDevices } from "../lib/devices";
import { exportFileName, formatBytes, formatDate, formatDuration, levelToUnit } from "../lib/formatting";
import { titleSchema } from "../lib/validation";
import { useLevel, useStore } from "../store";
import { Badge, Button, Card, Empty, Modal, PageHeader } from "../components/ui";
import { HERE, isAndroid } from "../lib/platform";

const BARS = 48;

/** Scrolling level history. Writes bar heights straight to the DOM: no React render per audio frame. */
function Waveform({ live }: { live: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const values = useRef<number[]>(new Array(BARS).fill(0));
  useEffect(() => {
    const paint = () => {
      const bars = ref.current?.children;
      if (!bars) return;
      for (let i = 0; i < bars.length; i++) (bars[i] as HTMLElement).style.transform = `scaleY(${Math.max(0.06, values.current[i]).toFixed(3)})`;
    };
    if (!live) {
      paint();
      return;
    }
    return useLevel.subscribe((s) => {
      if (s.source !== "recording") return;
      values.current.push(levelToUnit(s.rms));
      if (values.current.length > BARS) values.current.splice(0, values.current.length - BARS);
      paint();
    });
  }, [live]);
  return (
    <div className="wave" ref={ref} aria-hidden="true">
      {Array.from({ length: BARS }, (_, i) => (
        <span key={i} />
      ))}
    </div>
  );
}

function RenameDialog({ rec, onClose }: { rec: Recording; onClose: () => void }) {
  const [title, setTitle] = useState(rec.title);
  const [error, setError] = useState<string | null>(null);
  const save = async () => {
    const r = titleSchema.safeParse(title);
    if (!r.success) return setError(r.error.issues[0].message);
    try {
      await api.renameRecording(rec.id, r.data);
      onClose();
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  return (
    <Modal
      title="Rename recording"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" onClick={save}>
            Save
          </Button>
        </>
      }
    >
      <input className="input" value={title} maxLength={200} aria-label="Title" onChange={(e) => setTitle(e.target.value)} onKeyDown={(e) => e.key === "Enter" && save()} />
      {error && <p className="field-error">{error}</p>}
    </Modal>
  );
}

export default function Studio() {
  const recording = useStore((s) => s.recording);
  const settings = useStore((s) => s.settings)!;
  const libraryVersion = useStore((s) => s.libraryVersion);
  const toast = useStore((s) => s.toast);
  const go = useStore((s) => s.go);
  const [busy, setBusy] = useState(false);
  const [list, setList] = useState<Recording[] | null>(null);
  const [transcripts, setTranscripts] = useState<Record<string, string>>({});
  const [query, setQuery] = useState("");
  const [favOnly, setFavOnly] = useState(false);
  const [playing, setPlaying] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<Recording | null>(null);
  const [elapsed, setElapsed] = useState(0);
  const [exporting, setExporting] = useState<string | null>(null);
  const { devices } = useInputDevices();

  const state = recording?.state ?? "idle";
  const active = state !== "idle";

  useEffect(() => {
    const t = window.setTimeout(() => {
      api.listRecordings(query, favOnly).then(setList).catch((e) => {
        setList([]);
        toast("error", errorMessage(e));
      });
    }, 150);
    return () => window.clearTimeout(t);
  }, [query, favOnly, libraryVersion, toast]);

  useEffect(() => {
    api.recordingTranscripts().then(setTranscripts).catch(() => {});
  }, [libraryVersion]);


  // The duration comes from Rust (sample count), polled while recording.
  useEffect(() => {
    if (!active) return;
    setElapsed(recording?.durationMs ?? 0);
    const id = window.setInterval(() => {
      api.recordingStatus().then((s) => setElapsed(s.durationMs)).catch(() => {});
    }, 500);
    return () => window.clearInterval(id);
  }, [active, recording?.durationMs]);

  const run = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (r: Recording) => {
    if (settings.recording.confirmDelete) {
      const ok = await ask(`Delete the audio file of "${r.title}" from disk? Transcripts made from it stay in the Library.`, {
        title: "Delete recording",
        kind: "warning",
        okLabel: "Delete audio file",
        cancelLabel: "Keep",
      });
      if (!ok) return;
    }
    if (playing === r.id) setPlaying(null);
    run(() => api.deleteRecording(r.id));
  };

  /** A copy in the format the user picks in the save window. */
  const exportCopy = async (r: Recording) => {
    const path = await save({
      defaultPath: exportFileName(r.title, isAndroid ? "wav" : "mp3"),
      filters: (isAndroid ? ["WAV"] : ["MP3", "M4A", "FLAC", "WAV"]).map((name) => ({ name, extensions: [name.toLowerCase()] })),
    });
    if (!path) return;
    setExporting(r.id);
    try {
      await api.exportRecording(r.id, path);
      toast("success", "Copy saved");
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setExporting(null);
    }
  };

  const selectedId = settings.audio.inputDeviceId;
  const micName =
    active && recording?.device
      ? recording.device
      : selectedId
        ? (devices?.find((d) => d.id === selectedId)?.name ?? "Selected microphone")
        : isAndroid ? "Phone microphone" : `Windows default${devices?.find((d) => d.isDefault) ? ` (${devices.find((d) => d.isDefault)!.name})` : ""}`;

  return (
    <div className="page">
      <PageHeader title="Recording Studio" subtitle={`Record from your microphone. Files are saved on ${HERE} and never uploaded unless you transcribe them.`} />

      <Card>
        <div className={`rec-stage rec-state ${state}`}>
          <div className="row" style={{ gap: 12 }}>
            {state === "recording" && <span className="status-dot live" aria-hidden />}
            {state === "recording" && <Badge tone="bad">Recording</Badge>}
            {state === "paused" && <Badge tone="warn">Paused</Badge>}
            {!active && <Badge tone="neutral">Ready</Badge>}
          </div>
          <span className={`rec-timer ${active ? "" : "idle"}`} role="timer" aria-label="Recording length">
            {formatDuration(active ? elapsed : 0)}
          </span>
          <Waveform live={state === "recording"} />
          <div className="mic-meta">
            <span>
              <Mic size={13} aria-hidden /> {micName}
            </span>
            <span>WAV · 16-bit PCM · mono{active && recording?.sampleRate ? ` · ${(recording.sampleRate / 1000).toFixed(1)} kHz` : ""}</span>
            {active && recording && recording.droppedChunks > 0 && <span className="field-error">{recording.droppedChunks} audio chunk(s) dropped (PC too busy)</span>}
          </div>
          <div className="rec-controls">
            {!active ? (
              <Button variant="primary" size="lg" icon={<Circle size={14} fill="currentColor" />} busy={busy} onClick={() => run(() => api.startRecording())}>
                Start recording
              </Button>
            ) : (
              <>
                <Button size="lg" icon={state === "paused" ? <Play size={16} /> : <Pause size={16} />} disabled={busy} onClick={() => run(() => api.pauseRecording(state !== "paused"))}>
                  {state === "paused" ? "Resume" : "Pause"}
                </Button>
                <Button
                  variant="primary"
                  size="lg"
                  icon={<Square size={14} fill="currentColor" />}
                  busy={busy}
                  onClick={() =>
                    run(async () => {
                      const r = await api.stopRecording();
                      if (r) toast("success", `Saved "${r.title}"`);
                    })
                  }
                >
                  Stop and save
                </Button>
                <Button
                  variant="danger"
                  size="lg"
                  icon={<Trash2 size={16} />}
                  disabled={busy}
                  onClick={async () => {
                    const ok = await ask("Discard this recording? It will not be saved.", { title: "Discard recording", kind: "warning", okLabel: "Discard", cancelLabel: "Keep recording" });
                    if (ok) run(() => api.discardRecording());
                  }}
                >
                  Discard
                </Button>
              </>
            )}
          </div>
        </div>
      </Card>

      <Card
        title="Recordings"
        className="flush"
        actions={
          <>
            <div className="input-icon studio-search" style={isAndroid ? undefined : { width: 220 }}>
              <Search size={15} aria-hidden />
              <input className="input" placeholder="Search recordings" aria-label="Search recordings" value={query} onChange={(e) => setQuery(e.target.value)} />
            </div>
            <button className={`icon-btn ${favOnly ? "on" : ""}`} aria-pressed={favOnly} aria-label="Show favourites only" title="Show favourites only" onClick={() => setFavOnly(!favOnly)}>
              <Star size={17} fill={favOnly ? "currentColor" : "none"} />
            </button>
          </>
        }
      >
        {list == null ? (
          <p className="muted" style={{ padding: "var(--pad)" }}>
            Loading…
          </p>
        ) : list.length === 0 ? (
          <Empty icon={<AudioLines size={22} />} title={query || favOnly ? "No matching recordings" : "No recordings yet"}>
            {query || favOnly ? "Try a different search." : "Press Start recording above. Your recordings are listed here."}
          </Empty>
        ) : (
          <div className="list">
            {list.map((r) => (
              <div key={r.id} className="list-item" style={{ flexWrap: "wrap" }}>
                <button
                  className="list-play"
                  aria-label={playing === r.id ? `Close player for ${r.title}` : `Play ${r.title}`}
                  title={r.fileExists ? (playing === r.id ? "Close player" : "Play") : "The audio file is missing"}
                  disabled={!r.fileExists}
                  onClick={() => setPlaying(playing === r.id ? null : r.id)}
                >
                  {playing === r.id ? <X size={15} /> : <Play size={15} />}
                </button>
                <div className="list-main">
                  <span className="list-title">{r.title}</span>
                  <span className="list-sub">
                    <span>{formatDate(r.createdAt)}</span>
                    <span>{formatDuration(r.durationMs)}</span>
                    <span>{formatBytes(r.fileSizeBytes)}</span>
                    {r.sampleRate && <span>{(r.sampleRate / 1000).toFixed(1)} kHz</span>}
                    {!r.fileExists && <Badge tone="bad">File missing</Badge>}
                  </span>
                </div>
                <div className="list-actions">
                  <button className={`icon-btn ${r.isFavorite ? "on" : ""}`} aria-label={r.isFavorite ? "Remove from favourites" : "Add to favourites"} title={r.isFavorite ? "Remove from favourites" : "Add to favourites"} onClick={() => run(() => api.favoriteRecording(r.id, !r.isFavorite))}>
                    <Star size={16} fill={r.isFavorite ? "currentColor" : "none"} />
                  </button>
                  <button className="icon-btn" aria-label={`Rename ${r.title}`} title="Rename" onClick={() => setRenaming(r)}>
                    <Pencil size={16} />
                  </button>
                  {!isAndroid && <button className="icon-btn" aria-label={`Show ${r.title} in folder`} title="Show in folder" disabled={!r.fileExists} onClick={() => run(() => api.openRecordingExternal(r.id, true))}>
                    <FolderOpen size={16} />
                  </button>}
                  <button className="icon-btn" aria-label={`Save a copy of ${r.title}`} title={exporting === r.id ? "Saving the copy…" : isAndroid ? "Save a copy as WAV" : "Save a copy as MP3, M4A, FLAC or WAV"} disabled={!r.fileExists || exporting !== null} onClick={() => exportCopy(r)}>
                    <Download size={16} />
                  </button>
                  {transcripts[r.id] && (
                    <Button size="sm" variant="primary" icon={<BookText size={14} />} title="Read, correct or translate the transcript" onClick={() => go("library", transcripts[r.id])}>
                      Open transcript
                    </Button>
                  )}
                  <Button
                    size="sm"
                    icon={<FileText size={14} />}
                    disabled={!r.fileExists}
                    onClick={() =>
                      run(async () => {
                        await api.transcribeRecording(r.id);
                        toast("info", "Transcription started. Follow its progress in Transcribe Files.");
                        go("files");
                      })
                    }
                  >
                    {transcripts[r.id] ? "Transcribe again" : "Transcribe"}
                  </Button>
                  <button className="icon-btn danger" aria-label={`Delete the audio file of ${r.title}`} title="Delete audio file" onClick={() => remove(r)}>
                    <Trash2 size={16} />
                  </button>
                </div>
                {playing === r.id && (
                  <div className="list-player">
                    <AudioPlayer src={convertFileSrc(r.filePath)} title={r.title} durationMs={r.durationMs} onError={() => toast("error", "This recording could not be played.")} />
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </Card>
      {renaming && <RenameDialog rec={renaming} onClose={() => setRenaming(null)} />}
    </div>
  );
}
