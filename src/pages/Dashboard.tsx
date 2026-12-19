import { useEffect, useState } from "react";
import { HERE, isAndroid } from "../lib/platform";
import { Gauge, KeyRound, Sparkles, TriangleAlert } from "lucide-react";
import { ChevronRight, Icon, type IconId } from "../components/Icon";
import { HeaderTools } from "../components/HeaderTools";
import { api, errorMessage, type TranscriptSummary, type UsageSummary } from "../lib/tauri";
import { formatDate, formatDuration, formatSpan, providerName, SOURCE_LABELS } from "../lib/formatting";
import { modelFor, taskState, usable } from "../lib/providerState";
import { useStore } from "../store";
import { Badge, Button, Card, Empty, Kbd, PageHeader } from "../components/ui";

function greeting(now = new Date()): string {
  const h = now.getHours();
  return h < 5 ? "Good evening" : h < 12 ? "Good morning" : h < 17 ? "Good afternoon" : "Good evening";
}

export default function Dashboard() {
  const settings = useStore((s) => s.settings)!;
  const providers = useStore((s) => s.providers);
  const local = useStore((s) => s.local);
  const appInfo = useStore((s) => s.appInfo);
  const go = useStore((s) => s.go);
  const toast = useStore((s) => s.toast);
  const recording = useStore((s) => s.recording);
  const libraryVersion = useStore((s) => s.libraryVersion);
  const shortcutProblems = useStore((s) => s.shortcutProblems);
  const [week, setWeek] = useState<UsageSummary | null>(null);
  // Everything since the first use: the same numbers as "All time" in Statistics.
  const [total, setTotal] = useState<UsageSummary | null>(null);
  const [recent, setRecent] = useState<TranscriptSummary[] | null>(null);
  const [starting, setStarting] = useState(false);

  useEffect(() => {
    api.usageSummary("7").then(setWeek).catch(() => {});
    api.usageSummary("0").then(setTotal).catch(() => {});
    api
      .listTranscripts({ limit: 5, sort: "newest" })
      .then(setRecent)
      .catch(() => setRecent([]));
  }, [libraryVersion]);

  const live = taskState(providers, local, settings.ai, "live");
  const file = taskState(providers, local, settings.ai, "file");
  const enhance = settings.ai.enhancementEnabled
    ? taskState(providers, local, settings.ai, "text")
    : { kind: "notSelected" as const, label: "Turned off", tone: "neutral" as const };
  const anySource = providers.some((p) => p.hasKey) || !!local?.models.some((m) => m.installed);
  const liveReady = usable(live);
  const recActive = recording && recording.state !== "idle";

  const startRecording = async () => {
    if (recActive) return go("studio");
    setStarting(true);
    try {
      await api.startRecording();
      go("studio");
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setStarting(false);
    }
  };

  const services: Array<{ icon: IconId; name: string; provider: string; model: string; state: ReturnType<typeof taskState> }> = [
    { icon: "service-voice", name: "Voice typing", provider: settings.ai.liveProvider, model: modelFor(settings.ai, settings.ai.liveProvider, "live"), state: live },
    { icon: "service-file", name: "File transcription", provider: settings.ai.fileProvider, model: modelFor(settings.ai, settings.ai.fileProvider, "file"), state: file },
    { icon: "service-enhancement", name: "Text enhancement", provider: settings.ai.enhanceProvider, model: modelFor(settings.ai, settings.ai.enhanceProvider, "text"), state: enhance },
  ];

  return (
    <div className="page">
      <PageHeader
        title={settings.general.profileName ? `${greeting()}, ${settings.general.profileName}` : greeting()}
        subtitle={
          total && total.words > 0
            ? `Altogether you dictated and transcribed ${total.words.toLocaleString()} words in ${formatSpan(total.ms)} on ${total.activeDays} ${total.activeDays === 1 ? "day" : "days"}.`
            : "Voice typing, recordings and transcripts in one calm place."
        }
        actions={<HeaderTools />}
      />

      {!settings.general.profileName && (
        <button type="button" className="name-nudge" onClick={() => go("cloud")}>
          <span>Add your name and a picture</span>
          <small>so the greeting says “{greeting()}, your name”</small>
        </button>
      )}
      <div className="stat-strip" role="group" aria-label="All time">
        <div className="stat">
          <span className="stat-icon"><Icon id="stat-words" size={22} /></span>
          <div><strong>{(total?.words ?? 0).toLocaleString()}</strong><span>Words transcribed</span></div>
        </div>
        <div className="stat">
          <span className="stat-icon"><Icon id="stat-time" size={22} /></span>
          <div><strong>{formatSpan(total?.ms ?? 0)}</strong><span>Total time</span></div>
        </div>
        <div className="stat">
          <span className="stat-icon"><Icon id="stat-transcripts" size={22} /></span>
          <div><strong>{(total?.sessions ?? 0).toLocaleString()}</strong><span>Transcripts</span></div>
        </div>
        <div className="stat">
          <span className="stat-icon"><Icon id="stat-days" size={22} /></span>
          <div><strong>{total?.activeDays ?? 0}</strong><span>Days active</span></div>
        </div>
        <button type="button" className="stat-bars" aria-label="The last 14 days. See statistics" title="The last 14 days. See statistics" onClick={() => go("statistics")}>
          {(week?.days ?? []).slice(-14).map((d, _i, all) => {
            const top = Math.max(1, ...all.map((x) => x.words));
            return <i key={d.date} style={{ height: `${Math.max(8, Math.round((d.words / top) * 100))}%` }} />;
          })}
        </button>
      </div>

      {(!anySource || !liveReady) && (
        <Card title="Get started" description={isAndroid ? "Three short steps, with your own AI provider account." : "Three short steps. Work offline for free, or use your own cloud account."}>
          <ol className="steps">
            <li className={anySource ? "done" : ""}>
              <div>
                <strong>{isAndroid ? "Connect a provider" : "Download a speech model or connect a provider"}</strong>
                <p className="muted">{isAndroid ? "Add your API key. It is stored encrypted on this phone and stays there after updates." : "A speech model works offline without an API key. Cloud providers need a key, which is stored in Windows Credential Manager."}</p>
              </div>
            </li>
            <li className={liveReady ? "done" : ""}>
              <div>
                <strong>Choose what voice typing uses</strong>
                <p className="muted">Under AI Providers, set it in "Models in use". With a cloud provider, press Test live session.</p>
              </div>
            </li>
            <li>
              <div>
                <strong>Try it</strong>
                <p className="muted">
                  {isAndroid ? (
                    "Turn on the Voiscription voice keyboard in Voice Typing. Then tap a text box in any app, switch to that keyboard, tap the microphone and speak."
                  ) : (
                    <>
                      Click into any text box in another app and press <Kbd accel={settings.voice.shortcuts.toggle} />.
                    </>
                  )}
                </p>
              </div>
            </li>
          </ol>
          <div className="row">
            <Button variant="primary" icon={<KeyRound size={16} />} onClick={() => go("providers")}>
              Set up AI providers
            </Button>
          </div>
        </Card>
      )}

      {!isAndroid && shortcutProblems.length > 0 && (
        <div className="notice warn" role="alert">
          <TriangleAlert size={18} />
          <div>
            <strong>Some shortcuts are not active.</strong>
            {shortcutProblems.map((p) => (
              <p key={p.action} className="muted">
                {p.accelerator}: {p.error}
              </p>
            ))}
            <div className="row">
              <Button size="sm" onClick={() => go("settings")}>
                Change shortcuts
              </Button>
            </div>
          </div>
        </div>
      )}

      {appInfo?.lowResourceActive && (
        <div className="notice info">
          <Gauge size={18} />
          <p>Low-resource mode is on: fewer animations, one file at a time and lighter audio processing. Change it in Settings &gt; Performance.</p>
        </div>
      )}

      <div className="grid-3">
        <Card className="tile">
          <div className="row nowrap">
            <span className="tile-icon" aria-hidden>
              <Icon id="dashboard-voice-typing" size={22} />
            </span>
            <h2>Voice typing</h2>
          </div>
          {isAndroid ? (
            <p className="muted">Tap a text box in any app, then the floating dot or the microphone of the voice keyboard, and speak. Your words are written where the cursor is.</p>
          ) : (
            <p className="muted">
              Press <Kbd accel={settings.voice.shortcuts.toggle} /> in any app
              {settings.voice.pushToTalkEnabled && (
                <>
                  , or hold <Kbd accel={settings.voice.shortcuts.pushToTalk} />
                </>
              )}
              .
            </p>
          )}
          <Button variant="primary" onClick={() => go("voice")}>
            Open voice typing
          </Button>
        </Card>
        <Card className="tile">
          <div className="row nowrap">
            <span className="tile-icon" aria-hidden>
              <Icon id="dashboard-record-audio" size={22} />
            </span>
            <h2>Record audio</h2>
          </div>
          <p className="muted">Lossless WAV from your microphone, saved on {HERE}.</p>
          <Button busy={starting} onClick={startRecording}>
            {recActive ? "Go to the recording" : "Start recording"}
          </Button>
        </Card>
        <Card className="tile">
          <div className="row nowrap">
            <span className="tile-icon" aria-hidden>
              <Icon id="dashboard-transcribe-files" size={22} />
            </span>
            <h2>Transcribe files</h2>
          </div>
          <p className="muted">Audio and video files; long ones are split into parts automatically.</p>
          <Button onClick={() => go("files")}>Choose files</Button>
        </Card>
      </div>

      <Card title="AI services" actions={<Button size="sm" variant="ghost" onClick={() => go("providers")}>Manage</Button>}>
          <div className="grid-3">
            {services.map((s) => (
              <div key={s.name} className="row nowrap" style={{ justifyContent: "space-between" }}>
                <span className="service-icon" aria-hidden><Icon id={s.icon} size={22} /></span>
                <div className="stack" style={{ gap: 0, minWidth: 0, flex: 1 }}>
                  <span>{s.name}</span>
                  <span className="hint wrap-any" style={{ marginTop: 0 }}>
                    {s.provider ? providerName(s.provider) : "No provider chosen"}
                    {s.model && ` · ${s.model}`}
                  </span>
                </div>
                <Badge tone={s.state.tone}>{s.state.label}</Badge>
              </div>
            ))}
          </div>
      </Card>

      <Card title="Recent transcripts" className="flush" actions={<Button size="sm" variant="ghost" onClick={() => go("library")}>View library</Button>}>
        {recent == null ? (
          <p className="muted" style={{ padding: "var(--pad)" }}>
            Loading…
          </p>
        ) : recent.length === 0 ? (
          <Empty icon={<Icon id="library" size={22} />} title="Nothing here yet">
            Transcripts from voice typing, recordings and files appear here.
          </Empty>
        ) : (
          <div className="list">
            {recent.map((t) => (
              <div
                key={t.id}
                className="list-item clickable"
                onClick={() => go("library", t.id)}
                role="button"
                tabIndex={0}
                onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), go("library", t.id))}
              >
                <span className="doc-icon" aria-hidden>
                  <Icon id="recent-transcript" size={20} />
                </span>
                <div className="list-main">
                  <span className="list-title">{t.title}</span>
                  <span className="list-sub">
                    <span>{SOURCE_LABELS[t.sourceType] ?? t.sourceType}</span>
                    <span>{formatDate(t.createdAt)}</span>
                    {t.durationMs != null && <span>{formatDuration(t.durationMs)}</span>}
                    {t.hasEnhanced && (
                      <Badge tone="accent">
                        <Sparkles size={11} /> Enhanced
                      </Badge>
                    )}
                  </span>
                </div>
                <ChevronRight size={16} className="muted" aria-hidden />
              </div>
            ))}
          </div>
        )}
      </Card>
    </div>
  );
}
