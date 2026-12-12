import { useEffect, useRef, useState } from "react";
import {
  AudioLines,
  ChartColumn,
  PanelLeftClose,
  PanelLeftOpen,
  BookText,
  FileAudio,
  History,
  KeyRound,
  LayoutDashboard,
  Mic,
  Settings as SettingsIcon,
  Sparkles,
  X,
  CircleDot,
  CircleCheck,
  CircleAlert,
  Info,
  TriangleAlert,
} from "lucide-react";
import logo from "./assets/logo.png";
import { api, errorMessage, EVENTS, on, onVisible, type DictationStatePayload, type InstallProgress, type JobInfo, type LevelPayload, type NoticePayload, type RecordingStatus, type TextPayload, type AppSettings } from "./lib/tauri";
import { applyAppearance } from "./lib/appearance";
import { joinPhrase } from "./lib/formatting";
import { useLevel, useStore, type Page } from "./store";
import { Button, Modal } from "./components/ui";
import { WindowFrame } from "./components/WindowFrame";
import { ErrorBoundary } from "./components/ErrorBoundary";
import Dashboard from "./pages/Dashboard";
import VoiceTyping from "./pages/VoiceTyping";
import Studio from "./pages/Studio";
import TranscribeFiles from "./pages/TranscribeFiles";
import Library from "./pages/Library";
import Enhance from "./pages/Enhance";
import Providers from "./pages/Providers";
import Settings from "./pages/Settings";
import Statistics from "./pages/Statistics";
import Updates from "./pages/Updates";

const NAV: Array<{ id: Page; label: string; icon: typeof Mic } | "sep"> = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "voice", label: "Voice Typing", icon: Mic },
  { id: "studio", label: "Recording Studio", icon: AudioLines },
  { id: "files", label: "Transcribe Files", icon: FileAudio },
  { id: "library", label: "Library", icon: BookText },
  { id: "enhance", label: "AI Enhancement", icon: Sparkles },
  { id: "statistics", label: "Statistics", icon: ChartColumn },
  "sep",
  { id: "providers", label: "AI Providers", icon: KeyRound },
  { id: "settings", label: "Settings", icon: SettingsIcon },
  { id: "updates", label: "Update Log", icon: History },
];

function useBackendEvents() {
  useEffect(() => {
    const s = useStore;
    const subs = [
      // Meters are not drawn while the window is hidden or minimized, so skip the state updates too.
      onVisible<LevelPayload>(EVENTS.level, (p) => {
        if (document.hidden) return;
        useLevel.setState({ source: p.source, rms: p.rms, peak: p.peak, at: performance.now() });
      }),
      on<DictationStatePayload>(EVENTS.dictation, (p) => {
        // "connecting" is sent once per connection step, so only a new session clears the text.
        if (p.state === "connecting" && s.getState().dictation?.sessionId !== p.sessionId) {
          s.setState({ livePartial: "", livePartialId: "", liveText: "" });
        }
        // A finished session shows no unconfirmed words (an utterance that never got a final is not kept).
        if (p.state === "idle" || p.state === "cancelled" || p.state === "error") s.setState({ livePartial: "", livePartialId: "" });
        s.setState({ dictation: p });
        if (p.state === "error" && p.error) s.getState().toast("error", p.error);
      }),
      onVisible<TextPayload>(EVENTS.partial, (p) => s.setState({ livePartial: p.text, livePartialId: p.itemId })),
      on<TextPayload>(EVENTS.final, (p) =>
        s.setState((st) => ({
          liveText: joinPhrase(st.liveText, p.text, p.goesOn),
          // Finals come in typing order and may trail a newer utterance: keep that utterance's partial.
          ...(st.livePartialId === p.itemId ? { livePartial: "", livePartialId: "" } : {}),
        })),
      ),
      on<RecordingStatus>(EVENTS.recording, (p) => s.setState({ recording: p })),
      on<JobInfo>(EVENTS.job, (job) =>
        s.setState((st) => {
          const i = st.jobs.findIndex((j) => j.id === job.id);
          if (i === -1) return { jobs: [job, ...st.jobs] };
          const jobs = st.jobs.slice();
          jobs[i] = job;
          return { jobs };
        }),
      ),
      on<NoticePayload>(EVENTS.notice, (n) => s.getState().toast(n.level === "info" ? "info" : n.level, n.message)),
      on<{ message: string }>(EVENTS.providerError, (e) => s.getState().toast("error", e.message)),
      on<InstallProgress>(EVENTS.localInstall, (installing) => s.setState((st) => (st.local ? { local: { ...st.local, installing } } : {}))),
      on<null>(EVENTS.library, () => s.setState((st) => ({ libraryVersion: st.libraryVersion + 1 }))),
      on<null>(EVENTS.closeRequested, () => s.setState({ closePrompt: true })),
      on<AppSettings>(EVENTS.settings, (settings) => s.setState({ settings })),
    ];
    return () => {
      subs.forEach((p) => p.then((un) => un()));
    };
  }, []);
}

function CloseDialog() {
  const open = useStore((s) => s.closePrompt);
  const recording = useStore((s) => s.recording);
  const [busy, setBusy] = useState(false);
  if (!open) return null;
  const close = () => useStore.setState({ closePrompt: false });
  const isRec = recording && recording.state !== "idle";
  return (
    <Modal
      title="Quit Voiscrption?"
      onClose={close}
      footer={
        <>
          <Button onClick={close}>Keep working</Button>
          {isRec && (
            <Button
              variant="danger"
              busy={busy}
              onClick={async () => {
                setBusy(true);
                try {
                  await api.discardRecording();
                  await api.quitApp();
                } catch (e) {
                  useStore.getState().toast("error", errorMessage(e));
                  setBusy(false);
                }
              }}
            >
              Discard recording and quit
            </Button>
          )}
          <Button
            variant="primary"
            busy={busy}
            onClick={async () => {
              setBusy(true);
              await api.quitApp();
            }}
          >
            {isRec ? "Save recording and quit" : "Quit"}
          </Button>
        </>
      }
    >
      <p>
        {isRec
          ? "A recording is in progress. Saving keeps everything recorded so far."
          : "Voice typing or a transcription job is still running. Quitting stops it; finished parts of jobs are discarded."}
      </p>
    </Modal>
  );
}

function Toasts() {
  const toasts = useStore((s) => s.toasts);
  const dismiss = useStore((s) => s.dismissToast);
  return (
    <div className="toasts" role="status" aria-live="polite">
      {toasts.map((t) => (
        <div key={t.id} className={`toast ${t.level}`}>
          {t.level === "error" ? <CircleAlert size={17} /> : t.level === "warning" ? <TriangleAlert size={17} /> : t.level === "success" ? <CircleCheck size={17} /> : <Info size={17} />}
          <p>{t.message}</p>
          <button className="icon-btn" aria-label="Dismiss" onClick={() => dismiss(t.id)}>
            <X size={15} />
          </button>
        </div>
      ))}
    </div>
  );
}

export default function App() {
  const page = useStore((s) => s.page);
  const go = useStore((s) => s.go);
  const settings = useStore((s) => s.settings);
  const dictation = useStore((s) => s.dictation);
  const recording = useStore((s) => s.recording);
  const lowRes = useStore((s) => s.appInfo?.lowResourceActive ?? false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const updateSettings = useStore((s) => s.updateSettings);
  const mainRef = useRef<HTMLElement>(null);
  useBackendEvents();
  // Each page starts at the top.
  useEffect(() => {
    mainRef.current?.scrollTo(0, 0);
  }, [page]);

  useEffect(() => {
    useStore
      .getState()
      .loadAll()
      .catch((e) => setLoadError(errorMessage(e)));
  }, []);
  useEffect(() => {
    if (settings) applyAppearance(settings.appearance);
  }, [settings?.appearance]); // eslint-disable-line react-hooks/exhaustive-deps
  // Low-resource mode also drops decorative motion in the UI (see styles.css).
  useEffect(() => {
    document.documentElement.dataset.lowres = lowRes ? "on" : "off";
  }, [lowRes]);

  if (loadError) {
    return (
      <WindowFrame titleBar="windows">
        <div className="page" role="alert">
          <h1>Voiscrption could not start</h1>
          <p className="muted">{loadError}</p>
          <div className="row">
            <Button variant="primary" onClick={() => location.reload()}>
              Try again
            </Button>
          </div>
        </div>
      </WindowFrame>
    );
  }
  if (!settings)
    return (
      <WindowFrame titleBar="system">
        <div className="page muted" aria-busy="true">
          <span className="row">
            <span className="spinner" aria-hidden /> Loading…
          </span>
        </div>
      </WindowFrame>
    );

  const listening = dictation && ["connecting", "listening", "finishing"].includes(dictation.state);
  const isRec = recording && recording.state !== "idle";
  const collapsed = settings.appearance.sidebarCollapsed;
  const toggleLabel = collapsed ? "Expand sidebar" : "Collapse sidebar";

  return (
    <WindowFrame titleBar={settings.appearance.titleBar}>
    <div className="app" data-collapsed={collapsed || undefined}>
      <nav className="sidebar" aria-label="Main">
        <div className="brand">
          <img className="brand-mark" src={logo} alt="" width={34} height={34} />
          <span>Voiscrption</span>
          <button type="button" className="icon-btn sidebar-toggle" aria-label={toggleLabel} title={toggleLabel} aria-expanded={!collapsed} onClick={() => updateSettings((s) => void (s.appearance.sidebarCollapsed = !collapsed))}>
            {collapsed ? <PanelLeftOpen size={18} aria-hidden /> : <PanelLeftClose size={18} aria-hidden />}
          </button>
        </div>
        {NAV.map((n, i) =>
          n === "sep" ? (
            <div className="nav-sep" key={i} />
          ) : (
            <button key={n.id} className="nav-item" aria-current={page === n.id ? "page" : undefined} title={n.label} aria-label={n.label} onClick={() => go(n.id)}>
              <n.icon size={18} aria-hidden />
              <span>{n.label}</span>
            </button>
          ),
        )}
        <div className="sidebar-foot">
          {listening && (
            <button className="nav-item" title="Go to voice typing" onClick={() => go("voice")}>
              <span className="status-dot live" aria-hidden />
              <span className="label">{dictation?.stage === "reconnecting" ? "Reconnecting" : dictation?.state === "listening" ? "Listening" : dictation?.state === "connecting" ? "Connecting" : "Finishing"}</span>
            </button>
          )}
          {isRec && (
            <button className="nav-item" title="Go to the recording" onClick={() => go("studio")}>
              <CircleDot size={14} color="var(--bad)" />
              <span className="label">{recording?.state === "paused" ? "Recording paused" : "Recording"}</span>
            </button>
          )}
        </div>
      </nav>
      <main className="main" ref={mainRef}>
        <ErrorBoundary resetKey={page}>
        {page === "dashboard" && <Dashboard />}
        {page === "voice" && <VoiceTyping />}
        {page === "studio" && <Studio />}
        {page === "files" && <TranscribeFiles />}
        {page === "library" && <Library />}
        {page === "enhance" && <Enhance />}
        {page === "providers" && <Providers />}
        {page === "settings" && <Settings />}
        {page === "statistics" && <Statistics />}
        {page === "updates" && <Updates />}
        </ErrorBoundary>
      </main>
      <Toasts />
      <CloseDialog />
    </div>
    </WindowFrame>
  );
}
