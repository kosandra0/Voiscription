import { memo, useEffect, useState, type ReactNode } from "react";
import { Activity, Keyboard, Mic, RotateCcw, ShieldCheck, X } from "lucide-react";
import { Copy, Pause, Play, Stop as Square } from "../components/Icon";
import { api, errorMessage, type LatencyMetrics } from "../lib/tauri";
import { useInputDevices } from "../lib/devices";
import { providerName } from "../lib/formatting";
import { modelFor, taskState, usable } from "../lib/providerState";
import { supports } from "../lib/catalogue";
import { shortProvider, stateHint, stateTitle } from "../lib/live";
import { CopyDiagnosticsButton, LiveLevels, LiveTestButton } from "../components/ProviderCard";
import { ShortcutsCard, TypingCard } from "../components/VoiceOptions";
import { EngineSelect, LanguageSuggestion, LearnedCard, ModelSuggestion, OutputFields } from "../components/Output";
import { useLevel, useStore } from "../store";
import { FloatingButtonCard } from "../components/FloatingButtonCard";
import { HERE, isAndroid } from "../lib/platform";
import { Badge, Button, Card, Kbd, LevelMeter, PageHeader } from "../components/ui";

function LiveMeter({ active }: { active: boolean }) {
  const { rms, peak, source } = useLevel();
  return <LevelMeter rms={rms} peak={peak} active={active && source === "dictation"} />;
}

const LANGUAGE_PRESETS = [
  ["Automatic", ""],
  ["Hindi and English", "hi-IN, en-IN"],

  ["English (India)", "en-IN"],
  ["Hindi", "hi-IN"],
] as const;

/** Its own component: words arrive several times a second and must not redraw the whole page. */
const LiveTranscript = memo(function LiveTranscript({ note }: { note: ReactNode }) {
  const partial = useStore((s) => s.livePartial);
  const fullText = useStore((s) => s.liveText);
  const toast = useStore((s) => s.toast);
  return (
    <>
        <div className="transcript-live" aria-live="polite" aria-label="Live transcript">
          {fullText || partial ? (
            <>
              {fullText}
              {partial && <span className="partial"> {partial}</span>}
            </>
          ) : (
            <span className="muted">Your words appear here as you speak.</span>
          )}
        </div>
        <div className="row">
          <Button size="sm" icon={<Copy size={15} />} disabled={!fullText} onClick={() => api.copyText(fullText).then(() => toast("success", "Copied to clipboard"))}>
            Copy text
          </Button>
          <span className="legend" aria-hidden>
            <span>Confirmed text</span>
            <i>grey italic: still being recognised</i>
          </span>
          <span className="spacer" />
          {note}
        </div>
    </>
  );
});

export default function VoiceTyping() {
  const settings = useStore((s) => s.settings)!;
  const providers = useStore((s) => s.providers);
  const registry = useStore((s) => s.registry);
  const local = useStore((s) => s.local);
  const refreshProviders = useStore((s) => s.refreshProviders);
  const dictation = useStore((s) => s.dictation);
  const paused = useStore((s) => s.dictationPaused);
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const go = useStore((s) => s.go);
  const [busy, setBusy] = useState(false);
  const [metrics, setMetrics] = useState<LatencyMetrics[]>([]);
  const { devices } = useInputDevices();

  const state = dictation?.state ?? "idle";
  const active = ["connecting", "listening", "finishing"].includes(state);
  const provider = settings.ai.liveProvider;
  const entry = registry.find((p) => p.id === provider);
  const isLocal = provider === "local";
  const model = modelFor(settings.ai, provider, "live");
  const modelName = isLocal
    ? local?.models.find((m) => m.id === model)?.name
    : entry?.models.find((m) => m.useFor === "live" && m.id === model)?.name;
  const pstate = taskState(providers, local, settings.ai, "live");
  const failed = state === "error";
  // Offered after a failure; the user decides, the app never switches by itself.
  const alternatives = registry.filter((p) => p.id !== provider && supports(p, "live") && usable(taskState(providers, local, settings.ai, "live", p.id)));
  const ready = usable(pstate);

  useEffect(() => {
    if (active) return;
    api.dictationMetrics().then(setMetrics).catch(() => {});
    // A finished session may have proved something about the provider.
    refreshProviders();
  }, [active, refreshProviders]);

  const selectedId = settings.audio.inputDeviceId;
  const micName = active && dictation?.device
    ? dictation.device
    : selectedId
      ? (devices?.find((d) => d.id === selectedId)?.name ?? (devices ? "Selected microphone (not connected)" : "Selected microphone"))
      : isAndroid ? "Phone microphone" : `Windows default${devices?.find((d) => d.isDefault) ? ` (${devices.find((d) => d.isDefault)!.name})` : ""}`;

  const toggle = async () => {
    setBusy(true);
    try {
      if (active) await api.stopDictation();
      else await api.startDictation();
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const last = metrics[metrics.length - 1];
  const privacyNote = ready && !active ? (
            <span className="hint row" style={{ gap: 6 }}>
              <ShieldCheck size={14} aria-hidden />{" "}
              {isLocal ? `Audio stays on ${HERE}. Nothing is uploaded.` : `Audio streams to ${providerName(provider)} only while you dictate. Free limits or charges depend on your account.`}
            </span>
          ) : null;

  return (
    <div className="page">
      <PageHeader
        title="Voice Typing"
        subtitle={isAndroid ? "Speak in any app with the floating dot or the voice keyboard. Your words are written into the text box you are typing in." : "Speak anywhere in Windows. Your words are typed into the text box you have selected."}
        actions={provider ? <Badge tone={pstate.tone}>{pstate.label}</Badge> : null}
      />

      {!ready && (
        <div className="notice warn">
          <Mic size={18} />
          <div>
            <strong>Voice typing needs a provider.</strong>
            <p className="muted">{isAndroid ? "Connect a cloud provider with your own key under AI Providers." : "Download a speech model to work offline without an API key, or connect a cloud provider with your own key."}</p>
            <div className="row">
              <Button size="sm" variant="primary" onClick={() => go("providers")}>
                Set up voice typing
              </Button>
            </div>
          </div>
        </div>
      )}

      {isAndroid && <FloatingButtonCard />}

      <Card>
        <div className="mic-hero">
          <button
            className={`mic-button ${state}`}
            onClick={toggle}
            disabled={busy || (!ready && !active)}
            aria-label={active ? "Stop voice typing" : "Start voice typing"}
            aria-pressed={active}
            title={active ? "Stop and type the rest" : isAndroid ? "Start voice typing" : "Start voice typing, then click into a text box in any app"}
          >
            {active ? <Square size={30} fill="currentColor" /> : <Mic size={38} />}
          </button>
          <div className="mic-status">
            <strong aria-live="polite">{!ready && state === "idle" ? "Not set up yet" : paused && active ? "Paused" : stateTitle(dictation)}</strong>
            {state === "error" && dictation?.error ? (
              <span className="field-error" role="alert">
                {dictation.error}
              </span>
            ) : (
              <span className="muted">{!ready && state === "idle" ? "Choose a voice typing provider to start." : paused && active ? "The microphone is not listened to. Press Go on to continue." : stateHint(dictation)}</span>
            )}
          </div>
          {failed && (
            <div className="row" style={{ justifyContent: "center" }}>
              <Button variant="primary" icon={<RotateCcw size={15} />} busy={busy} disabled={!ready} onClick={toggle}>
                Try again
              </Button>
              {alternatives.map((p) => (
                <Button key={p.id} onClick={() => update((s) => void (s.ai.liveProvider = p.id as typeof provider))}>
                  Switch to {p.id === "local" ? `offline on ${HERE}` : shortProvider(p.id)}
                </Button>
              ))}
              <CopyDiagnosticsButton />
            </div>
          )}
          {/* Shortcuts exist only on a PC. */}
          {!isAndroid && <div className="mic-meta">
            <span>
              Toggle <Kbd accel={settings.voice.shortcuts.toggle} />
            </span>
            {settings.voice.pushToTalkEnabled && (
              <span>
                Hold to talk <Kbd accel={settings.voice.shortcuts.pushToTalk} />
              </span>
            )}
            {active ? (
              settings.voice.shortcuts.cancel && (
                <span>
                  End at once <Kbd accel={settings.voice.shortcuts.cancel} />
                </span>
              )
            ) : (
              <Button size="sm" variant="ghost" icon={<Keyboard size={14} />} onClick={() => document.getElementById("shortcuts")?.scrollIntoView({ block: "center" })}>
                Change shortcuts
              </Button>
            )}
          </div>}
          <div style={{ width: "min(420px, 100%)" }}>
            <LiveMeter active={active} />
          </div>
          <div className="mic-meta">
            <span>
              <Mic size={13} aria-hidden /> {micName}
            </span>
            {provider && (
              <span>
                {isLocal ? "Local / offline" : providerName(provider)} · <span title={model}>{modelName ?? (model || "no model set")}</span>
                {isLocal && local && ` · ${local.engineVersion}`}
              </span>
            )}
          </div>
          {active && (
            <div className="row" style={{ justifyContent: "center" }}>
              {state !== "finishing" && (
                <Button icon={paused ? <Play size={15} /> : <Pause size={15} />} title={paused ? undefined : "The microphone is not listened to until you go on"} onClick={() => api.pauseDictation(!paused).catch((e) => toast("error", errorMessage(e)))}>
                  {paused ? "Go on" : "Pause"}
                </Button>
              )}
              <Button variant="ghost" icon={<X size={16} />} onClick={() => api.cancelDictation().catch((e) => toast("error", errorMessage(e)))}>
                {settings.voice.cancelTypes ? "End now and type what was recognised" : "Cancel without typing"}
              </Button>
            </div>
          )}
        </div>

        <ModelSuggestion use="live" />
        <div className="grid-2 output-row" id="output">
          <EngineSelect use="live" />
          <OutputFields scope="voice" />
        </div>
        {active && <p className="hint">Translation and letters change at once, also for the sentence you are speaking. Another provider is used the next time you start.</p>}

        <LiveTranscript note={privacyNote} />
      </Card>

      {entry && !isLocal && (
        <Card
          title={`${entry.name} connection`}
          description="What has been verified with your key. One step does not prove the next."
          actions={
            <>
              <CopyDiagnosticsButton />
              {!active && ready && <LiveTestButton provider={provider} size="sm" />}
            </>
          }
        >
          <LiveLevels p={entry} />
        </Card>
      )}

      {/* A phone has no keyboard shortcuts for the whole system, and Android decides how text is written. */}
      {!isAndroid && <ShortcutsCard />}

      <div className="grid-2">
        {!isAndroid && <TypingCard />}
        <Card title="Languages you speak and vocabulary">
          {!isLocal && <LanguageSuggestion />}
          <label className="field">
            <span className="field-label">Languages you speak</span>
            <input
              className="input"
              key={settings.voice.language}
              placeholder="Automatic"
              disabled={isLocal}
              defaultValue={settings.voice.language}
              maxLength={60}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v !== settings.voice.language) update((s) => void (s.voice.language = v));
              }}
            />
            <span className="hint">{isLocal ? "Offline models understand one language each. Choose another model under AI Providers." : provider === "gemini"
                ? "Leave this on Automatic if you mix languages: Gemini then recognises each one by itself, also inside a sentence. If you speak only one language and it mishears you, name that one."
                : "Automatic: detected by the provider. If it picks the wrong language, name the ones you speak, for example hi-IN, en-IN."}</span>
          </label>
          {!isLocal && (
            <div className="row">
              {LANGUAGE_PRESETS.map(([label, value]) => (
                <Button key={label} size="sm" aria-pressed={settings.voice.language === value} onClick={() => update((s) => void (s.voice.language = value))}>
                  {label}
                </Button>
              ))}
            </div>
          )}
          <label className="field">
            <span className="field-label">Custom words</span>
            <textarea
              className="textarea"
              rows={5}
              placeholder={"One per line, e.g. product names"}
              defaultValue={settings.voice.vocabulary.join("\n")}
              onBlur={(e) => {
                const words = e.target.value.split("\n").map((w) => w.trim()).filter(Boolean);
                if (words.join("\n") !== settings.voice.vocabulary.join("\n")) update((s) => void (s.voice.vocabulary = words));
              }}
            />
            <span className="hint">{isLocal ? "Not used by offline models. Kept for cloud providers." : "Type names, brands and special words that the app often writes wrongly, one on each line, for example a friend's name or a product. They are sent to the speech provider as hints (up to 200) so that it spells them as you do."}</span>
          </label>
        </Card>
      </div>

      <LearnedCard />

      {last && (
        <Card
          title={
            <>
              <Activity size={16} /> Last session timing
            </>
          }
        >
          <div className="grid-3">
            <div className="stat">
              <span className="stat-value">{last.socketReadyMs ?? "–"} ms</span>
              <span className="stat-label">Connection ready</span>
            </div>
            <div className="stat">
              <span className="stat-value">{last.firstPartialMs ?? "–"} ms</span>
              <span className="stat-label">First words shown</span>
            </div>
            <div className="stat">
              <span className="stat-value">{last.firstFinalMs ?? "–"} ms</span>
              <span className="stat-label">First phrase confirmed</span>
            </div>
          </div>
          <p className="hint">
            Measured from pressing start on {HERE}. {last.utterances} phrase(s); {last.droppedAudioChunks} audio chunk(s) dropped. Only timings are kept, never your words.
          </p>
        </Card>
      )}
    </div>
  );
}
