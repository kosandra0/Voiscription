import { useEffect, useState } from "react";
import { Activity, Copy, Mic, ShieldCheck, Square, X } from "lucide-react";
import { api, errorMessage, type InputDevice, type LatencyMetrics } from "../lib/tauri";
import { providerName } from "../lib/formatting";
import { providerState, usable } from "../lib/providerState";
import { useLevel, useStore } from "../store";
import { Badge, Button, Card, Field, Kbd, LevelMeter, PageHeader, Segmented, Toggle } from "../components/ui";

function LiveMeter({ active }: { active: boolean }) {
  const { rms, peak, source } = useLevel();
  return <LevelMeter rms={rms} peak={peak} active={active && source === "dictation"} />;
}

const STATE_TITLE: Record<string, string> = {
  connecting: "Connecting…",
  listening: "Listening",
  finishing: "Finishing the last words…",
  idle: "Ready",
  error: "Stopped because of a problem",
  cancelled: "Cancelled",
};

const STATE_HINT: Record<string, string> = {
  connecting: "You can start speaking; audio is buffered while the connection opens.",
  listening: "Confirmed phrases are typed into the app you were using.",
  finishing: "Waiting for the provider to confirm what you said last.",
  idle: "Click into a text box in any app, then press your shortcut.",
  cancelled: "Nothing more will be typed.",
};

const MODE_HINT: Record<string, string> = {
  live: "Each phrase is typed as soon as the provider confirms it. Unconfirmed (grey) words are never typed.",
  onStop: "Everything is typed once, when you stop.",
  preview: "Nothing is typed into other apps. Review the text here and copy it.",
};

export default function VoiceTyping() {
  const settings = useStore((s) => s.settings)!;
  const providers = useStore((s) => s.providers);
  const dictation = useStore((s) => s.dictation);
  const partial = useStore((s) => s.livePartial);
  const finals = useStore((s) => s.liveFinals);
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const go = useStore((s) => s.go);
  const [busy, setBusy] = useState(false);
  const [metrics, setMetrics] = useState<LatencyMetrics[]>([]);
  const [devices, setDevices] = useState<InputDevice[] | null>(null);

  const state = dictation?.state ?? "idle";
  const active = ["connecting", "listening", "finishing"].includes(state);
  const provider = settings.ai.liveProvider;
  const model = provider === "openai" ? settings.ai.models.openaiLive : provider === "gemini" ? settings.ai.models.geminiLive : "";
  const pstate = providerState(providers, provider);
  const ready = usable(pstate);
  const fullText = finals.join(" ");

  useEffect(() => {
    if (!active) api.dictationMetrics().then(setMetrics).catch(() => {});
  }, [active]);
  useEffect(() => {
    api.listInputDevices().then(setDevices).catch(() => setDevices([]));
  }, []);

  const selectedId = settings.audio.inputDeviceId;
  const micName = active && dictation?.device
    ? dictation.device
    : selectedId
      ? (devices?.find((d) => d.id === selectedId)?.name ?? (devices ? "Selected microphone (not connected)" : "Selected microphone"))
      : `Windows default${devices?.find((d) => d.isDefault) ? ` (${devices.find((d) => d.isDefault)!.name})` : ""}`;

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

  return (
    <div className="page">
      <PageHeader
        title="Voice Typing"
        subtitle="Speak anywhere in Windows. Your words are typed into the app that had focus when you started."
        actions={provider ? <Badge tone={pstate.tone}>{pstate.label}</Badge> : null}
      />

      {!ready && (
        <div className="notice warn">
          <Mic size={18} />
          <div>
            <strong>Voice typing needs a provider.</strong>
            <p className="muted">Add an OpenAI or Gemini API key and choose it for voice typing under AI Providers.</p>
            <div className="row">
              <Button size="sm" variant="primary" onClick={() => go("providers")}>
                Set up AI providers
              </Button>
            </div>
          </div>
        </div>
      )}

      <Card>
        <div className="mic-hero">
          <button
            className={`mic-button ${state}`}
            onClick={toggle}
            disabled={busy || (!ready && !active)}
            aria-label={active ? "Stop voice typing" : "Start voice typing"}
            aria-pressed={active}
            title={active ? "Stop and type the rest" : "Start voice typing (types into this window's text only)"}
          >
            {active ? <Square size={30} fill="currentColor" /> : <Mic size={38} />}
          </button>
          <div className="mic-status">
            <strong aria-live="polite">{!ready && state === "idle" ? "Not set up yet" : STATE_TITLE[state]}</strong>
            {state === "error" && dictation?.error ? (
              <span className="field-error" role="alert">
                {dictation.error}
              </span>
            ) : (
              <span className="muted">{!ready && state === "idle" ? "Choose a voice typing provider to start." : STATE_HINT[state]}</span>
            )}
          </div>
          <div className="mic-meta">
            <span>
              Toggle <Kbd accel={settings.voice.shortcuts.toggle} />
            </span>
            {settings.voice.pushToTalkEnabled && (
              <span>
                Hold to talk <Kbd accel={settings.voice.shortcuts.pushToTalk} />
              </span>
            )}
            {active && (
              <span>
                Cancel <Kbd accel="Esc" />
              </span>
            )}
          </div>
          <div style={{ width: "min(420px, 100%)" }}>
            <LiveMeter active={active} />
          </div>
          <div className="mic-meta">
            <span>
              <Mic size={13} aria-hidden /> {micName}
            </span>
            {provider && (
              <span>
                {providerName(provider)} · <span className="mono">{model || "no model set"}</span>
              </span>
            )}
          </div>
          {active && (
            <Button variant="ghost" icon={<X size={16} />} onClick={() => api.cancelDictation().catch((e) => toast("error", errorMessage(e)))}>
              Cancel without typing
            </Button>
          )}
        </div>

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
          {ready && !active && (
            <span className="hint row" style={{ gap: 6 }}>
              <ShieldCheck size={14} aria-hidden /> Audio streams to {providerName(provider)} only while listening; usage is billed to your account.
            </span>
          )}
        </div>
      </Card>

      <div className="grid-2">
        <Card title="How text is inserted">
          <Field label="Insertion mode" hint={MODE_HINT[settings.voice.insertionMode]}>
            <Segmented
              ariaLabel="Insertion mode"
              value={settings.voice.insertionMode}
              onChange={(v) => update((s) => void (s.voice.insertionMode = v))}
              options={[
                { value: "live", label: "Live insertion" },
                { value: "onStop", label: "Insert when stopped" },
                { value: "preview", label: "Preview only" },
              ]}
            />
          </Field>
          <Field
            label="Type into"
            hint={
              settings.voice.targetPolicy === "original"
                ? "Phrases confirmed while another app has focus are not typed; they stay here so you can copy them."
                : "Text goes to whichever app has focus when each phrase is confirmed."
            }
          >
            <Segmented
              ariaLabel="Target window"
              value={settings.voice.targetPolicy}
              onChange={(v) => update((s) => void (s.voice.targetPolicy = v))}
              options={[
                { value: "original", label: "App where I started" },
                { value: "current", label: "App that has focus now" },
              ]}
            />
          </Field>
          <div className="divider" />
          <Toggle
            label="Copy to clipboard if typing fails"
            hint="If the app blocks typing (for example an administrator window), the session text is copied when you stop. Off: the clipboard is never touched."
            checked={settings.voice.clipboardFallback}
            onChange={(v) => update((s) => void (s.voice.clipboardFallback = v))}
          />
          <Toggle label="Save dictations to the library" checked={settings.voice.saveHistory} onChange={(v) => update((s) => void (s.voice.saveHistory = v))} />
          <Toggle
            label="Show floating widget while dictating"
            hint="A small always-on-top bar that never takes focus from your app."
            checked={settings.voice.widgetEnabled}
            onChange={(v) => update((s) => void (s.voice.widgetEnabled = v))}
          />
        </Card>
        <Card title="Language and vocabulary">
          <label className="field">
            <span className="field-label">Language</span>
            <input
              className="input"
              placeholder="Automatic"
              defaultValue={settings.voice.language}
              maxLength={12}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v !== settings.voice.language) update((s) => void (s.voice.language = v));
              }}
            />
            <span className="hint">Leave empty to detect automatically, or enter a code such as en, hi or es.</span>
          </label>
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
            <span className="hint">Sent to the provider as hints (up to 200 terms) to improve recognition of names and terms.</span>
          </label>
        </Card>
      </div>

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
            Measured from pressing start on this PC. {last.utterances} phrase(s); {last.droppedAudioChunks} audio chunk(s) dropped. Only timings are kept, never your words.
          </p>
        </Card>
      )}
    </div>
  );
}
