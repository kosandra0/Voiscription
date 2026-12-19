import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { CircleDot, CircleCheck, CircleAlert, Info, TriangleAlert, WifiOff, X } from "lucide-react";
import { Icon, PAGE_ICON } from "./components/Icon";
import { AnimatedLogo } from "./components/AnimatedLogo";
import type { UpdateStatus } from "./lib/cloud";
import { UpdateBanner } from "./components/UpdateBanner";
import CloudPage from "./pages/Cloud";
import { api, errorMessage, EVENTS, on, onVisible, type DictationStatePayload, type InstallProgress, type JobInfo, type LevelPayload, type NoticePayload, type RecordingStatus, type TextPayload, type TranslationProgress, type AppSettings } from "./lib/tauri";
import { applyAppearance } from "./lib/appearance";
import { paintBars, recolourDot } from "./lib/phone";
import { offlineMessage } from "./lib/connection";
import { joinPhrase } from "./lib/formatting";
import { firstChoice } from "./lib/catalogue";
import { useLevel, useStore, type Page } from "./store";
import { Button, Modal } from "./components/ui";
import { WindowFrame } from "./components/WindowFrame";
import { isAndroid } from "./lib/platform";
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
import About from "./pages/About";
import Guide from "./pages/Guide";
import Welcome from "./pages/Welcome";
import { ListeningPill } from "./components/ListeningPill";

const NAV: Array<{ id: Page; label: string } | "sep"> = [
  { id: "dashboard", label: "Dashboard" },
  { id: "voice", label: "Voice Typing" },
  { id: "studio", label: "Recording Studio" },
  { id: "files", label: "Transcribe Files" },
  { id: "library", label: "Library" },
  { id: "enhance", label: "AI Enhancement" },
  { id: "statistics", label: "Statistics" },
  "sep",
  { id: "cloud", label: "Account Management" },
  { id: "providers", label: "AI Providers" },
  { id: "settings", label: "Settings" },
  { id: "guide", label: "Guide" },
  { id: "updates", label: "Update Log" },
  { id: "about", label: "About" },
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
      on<boolean>(EVENTS.dictationPaused, (dictationPaused) => s.setState({ dictationPaused })),
      on<DictationStatePayload>(EVENTS.dictation, (p) => {
        // "connecting" is sent once per connection step, so only a new session clears the text.
        if (p.state === "connecting" && s.getState().dictation?.sessionId !== p.sessionId) {
          s.setState({ livePartial: "", livePartialId: "", liveText: "" });
        }
        // A finished session shows no unconfirmed words (an utterance that never got a final is not kept).
        if (p.state === "idle" || p.state === "cancelled" || p.state === "error") s.setState({ livePartial: "", livePartialId: "" });
        s.setState({ dictation: p });
        if (p.state !== "listening" && p.state !== "connecting") s.setState({ dictationPaused: false });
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
      on<TranslationProgress>(EVENTS.translation, (p) => s.setState((st) => (st.translating?.id === p.id ? { translating: { ...st.translating, done: p.done, total: p.total } } : {}))),
      on<null>(EVENTS.closeRequested, () => s.setState({ closePrompt: true })),
      on<boolean>(EVENTS.connection, (online) => {
        if (online && !s.getState().online) s.getState().toast("success", "You are connected to the internet again.");
        s.setState({ online, offlineSeen: false });
      }),
      on<Page>(EVENTS.openPage, (page) => s.getState().go(page)),
      on<UpdateStatus>(EVENTS.update, (update) => s.setState({ update })),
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
      title="Quit Voiscription?"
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

function QuestionDialog() {
  const q = useStore((s) => s.question);
  if (!q) return null;
  return (
    <Modal
      title={q.title}
      onClose={() => q.answer(false)}
      footer={
        <>
          <Button onClick={() => q.answer(false)}>{q.cancelLabel ?? "Cancel"}</Button>
          <Button variant={q.kind === "warning" ? "danger" : "primary"} onClick={() => q.answer(true)}>
            {q.okLabel ?? "OK"}
          </Button>
        </>
      }
    >
      <p>{q.message}</p>
    </Modal>
  );
}

/** Stays until the connection is back or the user closes it. */
function OfflineNotice() {
  const show = useStore((s) => !s.online && !s.offlineSeen);
  const ai = useStore((s) => s.settings!.ai);
  const local = useStore((s) => s.local);
  const update = useStore((s) => s.updateSettings);
  if (!show) return null;
  const { text, canSwitch } = offlineMessage(ai, local);
  const close = () => useStore.setState({ offlineSeen: true });
  return (
    <div className="offline-notice" role="alert">
      <WifiOff size={20} aria-hidden />
      <div>
        <strong>No internet connection</strong>
        <p>{text}</p>
        <div className="row">
          {canSwitch && (
            <Button
              size="sm"
              variant="primary"
              onClick={async () => {
                const model = local!.models.find((m) => m.id === ai.localModel && m.installed) ?? local!.models.find((m) => m.installed)!;
                const saved = await update((s) => {
                  s.ai.liveProvider = "local";
                  s.ai.fileProvider = "local";
                  s.ai.localModel = model.id;
                });
                if (saved) {
                  close();
                  useStore.getState().toast("success", `Voice typing and files now use ${model.name}. Change back under "Transcribe with" when you are online.`);
                }
              }}
            >
              Work offline
            </Button>
          )}
          <Button size="sm" onClick={close}>
            Close
          </Button>
        </div>
      </div>
    </div>
  );
}

/**
 * The page slides to its new place and the sidebar is uncovered. Only position and outline are animated, which the
 * graphics card does alone; animating the width would lay out the whole page again for every frame.
 */
function slideSidebar(app: HTMLElement | null, before: number) {
  const root = document.documentElement;
  const [side, main] = [app?.querySelector<HTMLElement>(".sidebar"), app?.querySelector<HTMLElement>(".main")];
  if (!side || !main || root.dataset.motion === "off" || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const by = before - side.offsetWidth;
  const timing = { duration: 1.2 * (parseFloat(getComputedStyle(root).getPropertyValue("--dur")) || 160), easing: "cubic-bezier(0.2, 0.7, 0.2, 1)" };
  main.animate([{ transform: `translateX(${by}px)` }, { transform: "none" }], timing);
  side.animate(by < 0 ? [{ clipPath: `inset(0 ${-by}px 0 0)` }, { clipPath: "inset(0)" }] : [{ opacity: 0.4 }, { opacity: 1 }], timing);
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
  /** The menu on a phone is open. */
  const [drawer, setDrawer] = useState(false);
  // Opening the menu adds a history entry, so Android's Back closes the menu and not the app.
  useEffect(() => {
    const back = () => setDrawer(false);
    window.addEventListener("popstate", back);
    return () => window.removeEventListener("popstate", back);
  }, []);
  const settings = useStore((s) => s.settings);
  const dictation = useStore((s) => s.dictation);
  const paused = useStore((s) => s.dictationPaused);
  const recording = useStore((s) => s.recording);
  const lowRes = useStore((s) => s.appInfo?.lowResourceActive ?? false);
  const online = useStore((s) => s.online);
  const [loadError, setLoadError] = useState<string | null>(null);
  const updateSettings = useStore((s) => s.updateSettings);
  const providers = useStore((s) => s.providers);
  const registry = useStore((s) => s.registry);
  const ai = settings?.ai;
  // A key alone does nothing until a provider is selected, so the first connected one is selected for the user.
  const choosing = useRef(false);
  useEffect(() => {
    const first = ai && !choosing.current ? firstChoice(registry, providers, ai) : null;
    if (!first) return;
    choosing.current = true;
    void updateSettings((s) => {
      s.ai.liveProvider = first.live as typeof s.ai.liveProvider;
      s.ai.fileProvider = first.file as typeof s.ai.fileProvider;
      s.ai.enhanceProvider = first.text as typeof s.ai.enhanceProvider;
    }).finally(() => {
      choosing.current = false;
    });
  }, [ai, providers, registry, updateSettings]);
  const mainRef = useRef<HTMLElement>(null);
  const appRef = useRef<HTMLDivElement>(null);
  /** Width of the sidebar before its button was pressed; -1 = no change to show. */
  const sideBefore = useRef(-1);
  const isCollapsed = settings?.appearance.sidebarCollapsed;
  useLayoutEffect(() => {
    if (sideBefore.current >= 0) slideSidebar(appRef.current, sideBefore.current);
    sideBefore.current = -1;
  }, [isCollapsed]);
  // The highlight behind the current menu entry glides to the entry that was chosen.
  const sideRef = useRef<HTMLElement>(null);
  const indRef = useRef<HTMLSpanElement>(null);
  const wasCollapsed = useRef(isCollapsed);
  const showsApp = !!settings?.general.onboardingDone;
  useLayoutEffect(() => {
    const [side, ind] = [sideRef.current, indRef.current];
    if (!side || !ind) return;
    const place = () => {
      const el = side.querySelector<HTMLElement>('.nav-item[aria-current="page"]');
      ind.style.opacity = el ? "1" : "0";
      if (!el) return;
      ind.style.width = `${el.offsetWidth}px`;
      ind.style.height = `${el.offsetHeight}px`;
      ind.style.transform = `translate(${el.offsetLeft}px, ${el.offsetTop}px)`;
    };
    // No gliding for the first placement or while the sidebar itself changes width.
    const jump = !ind.dataset.ready || wasCollapsed.current !== isCollapsed;
    wasCollapsed.current = isCollapsed;
    if (jump) ind.dataset.ready = "";
    place();
    if (jump) requestAnimationFrame(() => requestAnimationFrame(() => (ind.dataset.ready = "1")));
    const watch = new ResizeObserver(place);
    watch.observe(side);
    return () => watch.disconnect();
  }, [page, isCollapsed, showsApp]);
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
    // The floating dot over other apps follows the theme.
    if (settings && isAndroid) {
      void recolourDot();
      void paintBars(document.documentElement.dataset.tone === "light");
    }
  }, [settings?.appearance]); // eslint-disable-line react-hooks/exhaustive-deps
  // Low-resource mode also drops decorative motion in the UI (see styles.css).
  useEffect(() => {
    document.documentElement.dataset.lowres = lowRes ? "on" : "off";
  }, [lowRes]);

  if (loadError) {
    return (
      <WindowFrame titleBar="windows">
        <div className="page" role="alert">
          <h1>Voiscription could not start</h1>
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

  // The first pages: sign in, a name, get started. They use the plum theme whatever is saved.
  if (!settings.general.onboardingDone) {
    return (
      <WindowFrame titleBar={settings.appearance.titleBar}>
        <Welcome />
        <Toasts />
      </WindowFrame>
    );
  }

  const closeMenu = () => {
    setDrawer(false);
    if (history.state?.menu) history.back();
  };
  const listening = dictation && ["connecting", "listening", "finishing"].includes(dictation.state);
  const isRec = recording && recording.state !== "idle";
  // On a phone the sidebar is a menu that slides in over the page, and it is never narrowed to icons.
  const collapsed = settings.appearance.sidebarCollapsed && !isAndroid;
  const current = NAV.find((n): n is { id: Page; label: string } => n !== "sep" && n.id === page);
  const toggleLabel = collapsed ? "Expand sidebar" : "Collapse sidebar";

  return (
    <WindowFrame titleBar={settings.appearance.titleBar}>
    <div className="app" data-collapsed={collapsed || undefined} data-drawer={drawer || undefined} ref={appRef}>
      {isAndroid && (
        <header className="mobile-bar">
          <button type="button" className="icon-btn" aria-label="Open menu" aria-expanded={drawer} onClick={() => { history.pushState({ menu: true }, ""); setDrawer(true); }}>
            <Icon id="sidebar-expand" size={22} />
          </button>
          <span className="mobile-title">{current?.label ?? "Voiscription"}</span>
        </header>
      )}
      {isAndroid && drawer && <div className="drawer-scrim" aria-hidden onClick={closeMenu} />}
      <nav className="sidebar" aria-label="Main" ref={sideRef}>
        <span className="nav-indicator" ref={indRef} aria-hidden />
        <div className="brand">
          <AnimatedLogo className="brand-mark" size={42} />
          <span>Voiscription</span>
          {!isAndroid && (
            <button type="button" className="icon-btn sidebar-toggle" aria-label={toggleLabel} title={toggleLabel} aria-expanded={!collapsed} onClick={() => {
                sideBefore.current = appRef.current?.querySelector<HTMLElement>(".sidebar")?.offsetWidth ?? -1;
                updateSettings((s) => void (s.appearance.sidebarCollapsed = !collapsed));
              }}>
              <Icon id={collapsed ? "sidebar-expand" : "sidebar-collapse"} size={18} />
            </button>
          )}
        </div>
        {NAV.map((n, i) =>
          n === "sep" ? (
            <div className="nav-sep" key={i} />
          ) : (
            <button key={n.id} className="nav-item" aria-current={page === n.id ? "page" : undefined} title={collapsed ? n.label : undefined} aria-label={n.label} onClick={() => { closeMenu(); go(n.id); }}>
              <Icon id={PAGE_ICON[n.id]} size={18} />
              <span>{n.label}</span>
            </button>
          ),
        )}
        <div className="sidebar-foot">
          <div className="sys-status" role="status">
            <span className={`status-dot ${online ? "ok" : "warn"}`} aria-hidden />
            <span>{online ? "All systems ready" : "No internet connection"}</span>
          </div>
          {listening && (
            <button className="nav-item" title="Go to voice typing" onClick={() => go("voice")}>
              <span className="status-dot live" aria-hidden />
              <span className="label">{dictation?.stage === "reconnecting" ? "Reconnecting" : paused && dictation?.state === "listening" ? "Paused" : dictation?.state === "listening" ? "Listening" : dictation?.state === "connecting" ? "Connecting" : "Finishing"}</span>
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
        <UpdateBanner />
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
        {page === "guide" && <Guide />}
        {page === "updates" && <Updates />}
        {page === "about" && <About />}
        {page === "cloud" && <CloudPage />}
        </ErrorBoundary>
      </main>
      <OfflineNotice />
      <ListeningPill />
      <Toasts />
      <CloseDialog />
      <QuestionDialog />
    </div>
    </WindowFrame>
  );
}
