import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { CircleX, FileAudio, RotateCcw, TriangleAlert, X } from "lucide-react";
import { CheckCircle as CircleCheck, Upload } from "../components/Icon";
import { api, errorMessage, type FfmpegStatus, type JobInfo } from "../lib/tauri";
import { formatDuration, jobEstimate, providerName } from "../lib/formatting";
import { modelFor, taskState, usable, writerOf } from "../lib/providerState";
import { useStore } from "../store";
import { Badge, Button, Card, Empty, PageHeader, Progress, Toggle } from "../components/ui";
import { EngineSelect, ModelSuggestion, OutputFields } from "../components/Output";
import { HERE, isAndroid } from "../lib/platform";

const AUDIO = ["wav", "mp3", "m4a", "aac", "flac", "ogg", "opus", "wma", "webm"];
const VIDEO = ["mp4", "mov", "mkv", "avi", "webm", "m4v"];

const STATUS: Record<string, { label: string; tone: "neutral" | "good" | "warn" | "bad" | "accent" }> = {
  queued: { label: "Queued", tone: "neutral" },
  preparing: { label: "Preparing", tone: "accent" },
  transcribing: { label: "Transcribing", tone: "accent" },
  completed: { label: "Done", tone: "good" },
  failed: { label: "Failed", tone: "bad" },
  cancelled: { label: "Cancelled", tone: "neutral" },
};

function JobRow({ job }: { job: JobInfo }) {
  const go = useStore((s) => s.go);
  const toast = useStore((s) => s.toast);
  const running = ["queued", "preparing", "transcribing"].includes(job.status);
  const [now, setNow] = useState(Date.now());
  const timing = running && job.partStartedAt != null;
  // Ticks only while a part is being transcribed.
  useEffect(() => {
    if (!timing) return;
    setNow(Date.now());
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [timing, job.partStartedAt]);
  const { fraction, text: timeLeft } = jobEstimate(job, now);
  return (
    <div className="list-item" style={{ alignItems: "flex-start" }}>
      <div style={{ paddingTop: 2 }}>
        {job.status === "completed" ? (
          <CircleCheck size={18} color="var(--good)" aria-hidden />
        ) : job.status === "failed" ? (
          <CircleX size={18} color="var(--bad)" aria-hidden />
        ) : (
          <FileAudio size={18} className="muted" aria-hidden />
        )}
      </div>
      <div className="list-main" style={{ gap: 6 }}>
        <span className="list-title">
          {job.title} <Badge tone={STATUS[job.status]?.tone ?? "neutral"}>{STATUS[job.status]?.label ?? job.status}</Badge>
        </span>
        <span className="list-sub">
          <span>{job.stage}</span>
          {running && timeLeft && <span>{timeLeft}</span>}
          {job.chunksTotal > 1 && (
            <span>
              {job.chunksDone}/{job.chunksTotal} parts
            </span>
          )}
          {job.durationMs != null && <span>{formatDuration(job.durationMs)}</span>}
          <span>
            {providerName(job.provider)} · {job.model}
          </span>
        </span>
        {running && <Progress value={job.status === "transcribing" ? fraction : null} label={`Progress for ${job.title}`} />}
        {running && job.note && <p className="hint">{job.note}</p>}
        {job.error && <p className="field-error">{job.error}</p>}
        {job.status === "failed" && (
          <p className="hint">
            Retry uses the provider chosen below{job.chunksDone > 0 ? ` and continues from part ${job.chunksDone + 1}; finished parts are kept, if the new provider takes parts of that length` : ""}.
          </p>
        )}
      </div>
      <div className="row">
        {job.status === "completed" && job.transcriptId && (
          <Button size="sm" variant="primary" onClick={() => go("library", job.transcriptId)}>
            Open transcript
          </Button>
        )}
        {job.status === "failed" && (
          <Button size="sm" icon={<RotateCcw size={14} />} onClick={() => api.retryJob(job.id).catch((e) => toast("error", errorMessage(e)))}>
            Retry
          </Button>
        )}
        {(running || job.status === "failed") && (
          <Button size="sm" variant="ghost" icon={<X size={14} />} onClick={() => api.cancelJob(job.id).catch((e) => toast("error", errorMessage(e)))}>
            {running ? "Cancel" : "Discard"}
          </Button>
        )}
      </div>
    </div>
  );
}

export default function TranscribeFiles() {
  const settings = useStore((s) => s.settings)!;
  const providers = useStore((s) => s.providers);
  const registry = useStore((s) => s.registry);
  const local = useStore((s) => s.local);
  const jobs = useStore((s) => s.jobs);
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const go = useStore((s) => s.go);
  const [ffmpeg, setFfmpeg] = useState<FfmpegStatus | null>(null);
  const [over, setOver] = useState(false);
  const [busy, setBusy] = useState(false);

  const provider = settings.ai.fileProvider;
  const isLocal = provider === "local";
  const model = modelFor(settings.ai, provider, "file");
  const modelName = (isLocal ? local?.models.find((m) => m.id === model)?.name : registry.find((p) => p.id === provider)?.models.find((m) => m.useFor === "file" && m.id === model)?.name) ?? model;
  const ready = usable(taskState(providers, local, settings.ai, "file"));

  useEffect(() => {
    api.ffmpegStatus().then(setFfmpeg).catch(() => {});
    api.listJobs().then((j) => useStore.setState({ jobs: j })).catch(() => {});
  }, [settings.media.ffmpegDir]);

  const submit = async (paths: string[]) => {
    if (!paths.length) return;
    setBusy(true);
    try {
      const created = await api.importFiles(paths);
      toast("info", `${created.length} file(s) added to the queue.`);
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  // Native drag-and-drop gives real file paths.
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter" || p.type === "over") setOver(true);
      else if (p.type === "leave") setOver(false);
      else if (p.type === "drop") {
        setOver(false);
        if (ready) submit(p.paths);
        else toast("warning", "Set up a file transcription provider first.");
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, [ready]); // eslint-disable-line react-hooks/exhaustive-deps

  const pick = async () => {
    const sel = await open({
      multiple: true,
      directory: false,
      filters: [
        { name: "Audio and video", extensions: [...new Set([...AUDIO, ...VIDEO])] },
        { name: "Audio", extensions: AUDIO },
        { name: "Video", extensions: VIDEO },
      ],
    });
    if (!sel) return;
    submit(Array.isArray(sel) ? sel : [sel]);
  };

  const finished = jobs.some((j) => ["completed", "failed", "cancelled"].includes(j.status));

  // With files in it, the queue comes first: its progress must be visible without scrolling.
  const queue = (
    <Card
      title="Queue"
      className="flush"
      actions={
        finished ? (
          <Button
            size="sm"
            variant="ghost"
            onClick={async () => {
              await api.clearFinishedJobs();
              useStore.setState({ jobs: await api.listJobs() });
            }}
          >
            Clear finished
          </Button>
        ) : null
      }
    >
      {jobs.length === 0 ? (
        <Empty icon={<FileAudio size={26} />} title="No files in the queue">
          Long files are split into parts and sent one part at a time. Finished transcripts are saved to the Library.
        </Empty>
      ) : (
        <div className="list">
          {jobs.map((j) => (
            <JobRow key={j.id} job={j} />
          ))}
        </div>
      )}
    </Card>
  );

  return (
    <div className="page">
      <PageHeader
        title="Transcribe Files"
        subtitle={
          isLocal
            ? `Audio and video files are converted and transcribed on ${HERE}. Nothing is uploaded.`
            : `Audio and video files are converted to speech-only audio on ${HERE}, split into parts and sent to your provider.`
        }
        actions={
          ready ? (
            <>
              <Badge tone="outline">
                {isLocal ? "Local / offline" : providerName(provider)} · {modelName}
              </Badge>
              <Button size="sm" variant="ghost" onClick={() => go("providers")}>
                Change
              </Button>
            </>
          ) : null
        }
      />

      {!ready && (
        <div className="notice warn">
          <TriangleAlert size={18} />
          <div>
            <strong>Choose a file transcription provider and model.</strong>
            <p className="muted">{isAndroid ? "Connect a cloud provider with your own key under AI Providers." : "Work offline with a downloaded speech model, or connect a cloud provider with your own key."}</p>
            <div className="row">
              <Button size="sm" variant="primary" onClick={() => go("providers")}>
                Set up AI providers
              </Button>
            </div>
          </div>
        </div>
      )}

      {!isAndroid && ffmpeg && !ffmpeg.found && (
        <div className="notice warn">
          <TriangleAlert size={18} />
          <div>
            <strong>FFmpeg not found.</strong>
            <p className="muted">
              WAV files and your own recordings work without it. For MP3, M4A, MP4 and other formats, install FFmpeg (it includes ffmpeg.exe and ffprobe.exe) and select its folder in Settings &gt; Media, or add it to PATH.
            </p>
            <div className="row">
              <Button size="sm" onClick={() => go("settings")}>
                Open settings
              </Button>
            </div>
          </div>
        </div>
      )}

      {jobs.length > 0 && queue}

      {ready && (
        <Card title="How to write the transcript">
          <ModelSuggestion use="file" />
          <div className="grid-2 output-row">
            <EngineSelect use="file" />
            <OutputFields scope="media" />
          </div>
          <Toggle
            label="Correct grammar and misheard words"
            hint={
              writerOf(settings, "media") === "local"
                ? "Choose a provider under \"Correct and translate with\". Until then, offline transcripts keep the recognised words."
                : `The finished text is sent to ${providerName(writerOf(settings, "media"))} in parts of about 500 words. The Library keeps the original too.`
            }
            checked={settings.media.correct}
            onChange={(v) => update((s) => void (s.media.correct = v))}
          />
          <Toggle
            label="Tell speakers apart"
            hint={
              provider === "gemini"
                ? "For meetings, interviews and calls: each person's words are written as \"Speaker 1: …\", \"Speaker 2: …\". You can put in the real names in the Library. Very similar voices and people talking over each other can be mixed up."
                : provider === "openai"
                  ? "With OpenAI, choose a model whose name contains \"diarize\". Speakers are named only in recordings short enough for one part. Gemini also does it for long meetings."
                  : "Works with Gemini. This provider writes one continuous text."
            }
            checked={settings.media.speakers}
            onChange={(v) => update((s) => void (s.media.speakers = v))}
          />
        </Card>
      )}

      <div className={`dropzone ${over ? "over" : ""}`}>
        <Upload size={28} className="muted" aria-hidden />
        <strong>Drop audio or video files here</strong>
        <div className="formats" aria-label="Supported formats">
          <Badge tone="good">{isAndroid ? "WAV" : "WAV · no FFmpeg needed"}</Badge>
          {[...new Set([...AUDIO, ...VIDEO])]
            .filter((e) => e !== "wav")
            .map((e) => (
              <Badge key={e} tone={ffmpeg?.found ? "neutral" : "outline"}>
                {e.toUpperCase()}
              </Badge>
            ))}
        </div>
        {!isAndroid && ffmpeg && !ffmpeg.found && <span className="hint">Formats other than WAV need FFmpeg.</span>}
        <Button variant="primary" busy={busy} disabled={!ready} onClick={pick}>
          Choose files
        </Button>
        {!isAndroid && ffmpeg?.found && <span className="hint">FFmpeg {ffmpeg.version ?? ""} ({ffmpeg.source})</span>}
      </div>

      {jobs.length === 0 && queue}
    </div>
  );
}
