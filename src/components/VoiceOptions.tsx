// Voice typing options shown both on the Voice Typing page and in Settings.
import { memo, useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/tauri";
import { providerName } from "../lib/formatting";
import { writerOf } from "../lib/providerState";
import { useStore } from "../store";
import { Button, Card, Field, Segmented, Select, Toggle } from "./ui";
import { ShortcutInput } from "./ShortcutInput";

const DEFAULT_SHORTCUTS = { toggle: "Ctrl+Shift+Space", pushToTalk: "Ctrl+Alt+Space", widget: "Ctrl+Shift+V", cancel: "Escape" };

export const ShortcutsCard = memo(function ShortcutsCard() {
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const problems = useStore((s) => s.shortcutProblems);
  const toast = useStore((s) => s.toast);
  const sc = settings.voice.shortcuts;
  const setShortcut = (k: keyof typeof sc) => (v: string) => {
    const others = Object.entries(sc).filter(([key]) => key !== k).map(([, val]) => val.toLowerCase());
    if (v && others.includes(v.toLowerCase())) return toast("error", `${v} is already used by another Voiscription shortcut.`);
    update((s) => void (s.voice.shortcuts[k] = v));
  };
  const problemFor = (action: string) => problems.find((p) => p.action === action)?.error;

  return (
    <Card title="Shortcuts" id="shortcuts" description="Click a shortcut, then press your own key combination. Backspace clears it. Shortcuts work in every app.">
      <div className="grid-2">
        <Field label="Start / stop voice typing" error={problemFor("toggle")}>
          <ShortcutInput ariaLabel="Toggle voice typing shortcut" value={sc.toggle} onChange={setShortcut("toggle")} />
        </Field>
        <Field label="Hold to talk" error={problemFor("pushToTalk")}>
          <ShortcutInput ariaLabel="Push to talk shortcut" value={sc.pushToTalk} onChange={setShortcut("pushToTalk")} />
        </Field>
        <Field label="Show / hide widget" error={problemFor("widget")}>
          <ShortcutInput ariaLabel="Widget shortcut" value={sc.widget} onChange={setShortcut("widget")} />
        </Field>
        <Field label="End voice typing at once" error={problemFor("cancel")} hint="Taken only while voice typing runs. If other programs need Esc, choose another key, such as Pause, F8 or Ctrl+Alt+X.">
          <ShortcutInput ariaLabel="Cancel shortcut" value={sc.cancel} onChange={setShortcut("cancel")} single />
        </Field>
      </div>
      <Toggle
        label="Type what was recognised when I cancel"
        hint={settings.voice.cancelTypes ? "The cancel key and the X on the widget stop the microphone and type your words at once, without waiting for corrections. Press again to stop all waiting." : "Cancelling throws away the words that were not typed yet. They stay in the Library if you save your dictations."}
        checked={settings.voice.cancelTypes}
        onChange={(v) => update((s) => void (s.voice.cancelTypes = v))}
      />
      <Toggle
        label="Enable hold-to-talk"
        hint="Hold the keys while you speak. Your words are typed when you let go."
        checked={settings.voice.pushToTalkEnabled}
        onChange={(v) => update((s) => void (s.voice.pushToTalkEnabled = v))}
      />
      <div className="row">
        <Button size="sm" variant="ghost" onClick={() => update((s) => void (s.voice.shortcuts = { ...DEFAULT_SHORTCUTS }))}>
          Restore default shortcuts
        </Button>
      </div>
    </Card>
  );
});

/** Windows blocks typing into administrator windows unless Voiscription runs as administrator itself. */
function AdminToggle() {
  const wanted = useStore((s) => s.settings!.general.runAsAdmin);
  const elevated = useStore((s) => s.appInfo?.system.elevated ?? false);
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const [busy, setBusy] = useState(false);
  const restart = async () => {
    setBusy(true);
    try {
      await api.restartAsAdmin();
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <Toggle
        label="Type into administrator apps"
        hint="For windows such as an administrator PowerShell. Voiscription then starts as administrator, and Windows asks you to allow it each time. Files cannot be dragged in from Explorer while it does; use the Choose files button."
        checked={wanted}
        onChange={(x) => update((s) => void (s.general.runAsAdmin = x))}
      />
      {wanted && !elevated && (
        <div className="row">
          <Button size="sm" variant="primary" busy={busy} onClick={restart}>
            Restart as administrator
          </Button>
          <span className="hint">Not active yet.</span>
        </div>
      )}
      {elevated && <p className="hint">{wanted ? "Active: Voiscription is running as administrator." : "Voiscription runs as administrator until you quit it."}</p>}
    </>
  );
}

/** The widget follows when the slider rests. */
function WidgetSize() {
  const saved = useStore((s) => s.settings!.voice.widgetSize);
  const compact = useStore((s) => s.settings!.voice.widgetCompact);
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const [size, setSize] = useState(saved);
  const timer = useRef(0);
  useEffect(() => setSize(saved), [saved]);
  const change = (x: number) => {
    setSize(x);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => update((s) => void (s.voice.widgetSize = x)), 250);
  };
  return (
    <div className="field">
      <label className="field-label" htmlFor="widget-size">
        Size of the widget
      </label>
      <div className="radius-row">
        <input id="widget-size" className="range" type="range" min={60} max={130} step={5} value={size} aria-valuetext={`${size} percent`} onChange={(e) => change(Number(e.target.value))} />
        <output className="radius-value" htmlFor="widget-size">
          {size} %
        </output>
        <Button size="sm" disabled={size === 85} onClick={() => change(85)}>
          Reset
        </Button>
      </div>
      <div className="row">
        <Button size="sm" aria-pressed={compact} title="One line without the recognised words" onClick={() => update((s) => void (s.voice.widgetCompact = !compact))}>
          {compact ? "Show the words" : "Small widget"}
        </Button>
        <Button size="sm" onClick={() => api.setWidgetVisible(true).catch((e) => toast("error", errorMessage(e)))}>
          Show the widget
        </Button>
      </div>
    </div>
  );
}

export const TypingCard = memo(function TypingCard() {
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const v = settings.voice;
  const inApp = v.insertionMode === "preview";
  return (
    <Card title="Where your words go" id="voice-typing">
      <Field
        label="Put the text in"
        hint={inApp ? "Nothing is typed into other apps. Read the text here and copy it." : "Click into any text box, such as a chat, a document or a browser, and speak."}
      >
        <Segmented
          ariaLabel="Put the text in"
          value={inApp ? "app" : "box"}
          onChange={(x) => update((s) => void (s.voice.insertionMode = x === "app" ? "preview" : "live"))}
          options={[
            { value: "box", label: "The selected text box" },
            { value: "app", label: "Voiscription only" },
          ]}
        />
      </Field>
      {!inApp && (
        <>
          <Field label="When" hint={v.insertionMode === "live" ? "Each phrase is typed as soon as it is confirmed. Grey words are not typed yet." : "Everything is typed once, when you stop."}>
            <Segmented
              ariaLabel="When the text is typed"
              value={v.insertionMode}
              onChange={(x) => update((s) => void (s.voice.insertionMode = x))}
              options={[
                { value: "live", label: "While I speak" },
                { value: "onStop", label: "When I stop" },
              ]}
            />
          </Field>
          <Field
            label="If I switch to another app"
            hint={
              v.targetPolicy === "original"
                ? "Text is typed only into the app where you started. Phrases confirmed elsewhere stay in Voiscription."
                : "Text goes to whichever app you are using when a phrase is confirmed, also when you start from this window."
            }
          >
            <Segmented
              ariaLabel="If I switch to another app"
              value={v.targetPolicy}
              onChange={(x) => update((s) => void (s.voice.targetPolicy = x))}
              options={[
                { value: "current", label: "Follow me" },
                { value: "original", label: "Stay with the first app" },
              ]}
            />
          </Field>
          <Toggle
            label="Copy to clipboard if typing fails"
            hint="The text is copied when you stop, so you can paste it."
            checked={v.clipboardFallback}
            onChange={(x) => update((s) => void (s.voice.clipboardFallback = x))}
          />
          <AdminToggle />
        </>
      )}
      <div className="divider" />
      <Toggle
        label="Smart formatting"
        hint={
          v.smartFormat && writerOf(settings, "voice") === "local"
            ? "Not used now: offline models cannot do it. Choose a provider under \"Correct and translate with\" at the top of this page; only the text is sent."
            : `Adds punctuation and corrects your words, phrase by phrase. They are sent as text to ${providerName(writerOf(settings, "voice")) || "the provider you chose"}, which takes a moment and counts towards its limits. The Library keeps the original too.`
        }
        checked={v.smartFormat}
        onChange={(x) => update((s) => void (s.voice.smartFormat = x))}
      />
      {v.smartFormat && (
        <Field
          label="How much to correct"
          hint={
            v.correction === "full"
              ? "Writes what you meant in correct sentences, in any language, and replaces misheard words with the likely one. Example: \"yesterday I go to market\" becomes \"Yesterday I went to the market.\""
              : "Keeps your own wording: punctuation, quotation marks and small slips only."
          }
        >
          <Segmented
            ariaLabel="How much to correct"
            value={v.correction}
            onChange={(x) => update((s) => void (s.voice.correction = x))}
            options={[
              { value: "full", label: "Full grammar" },
              { value: "light", label: "Small fixes" },
            ]}
          />
        </Field>
      )}
      {v.smartFormat && settings.ai.liveProvider === "gemini" && (
        <Toggle
          label="Listen again before writing"
          hint={
            writerOf(settings, "voice") === "gemini"
              ? "The text model hears each phrase as well as reading it. That finds misheard words, keeps Hindi and other languages as you said them, and lets punctuation follow your tone. Your speech goes to Gemini a second time, which counts towards its limits."
              : `Gemini hears each phrase a second time, without seeing its first text. ${providerName(writerOf(settings, "voice"))} then gets both versions and picks the right words. Recommended: it finds most misheard words. Your speech goes only to Gemini and counts towards its limits.`
          }
          checked={v.listenAgain}
          onChange={(x) => update((s) => void (s.voice.listenAgain = x))}
        />
      )}
      {v.smartFormat && writerOf(settings, "voice") === "gemini" && settings.ai.liveProvider === "gemini" && (
        <Toggle
          label="Best quality first"
          hint="Your chosen text model corrects each phrase before Gemini's quick one is asked. It understands more, but it is slower and its free limit is smaller. Leave this off if text arrives late."
          checked={v.careful}
          onChange={(x) => update((s) => void (s.voice.careful = x))}
        />
      )}
      <Field label="Stop by itself when I am silent" hint={v.idleStopMinutes ? "Counted from the last recognised word. Your text is kept." : "Voice typing runs until you stop it."}>
        <Select
          ariaLabel="Stop by itself when I am silent"
          value={String(v.idleStopMinutes)}
          onChange={(x) => update((s) => void (s.voice.idleStopMinutes = Number(x)))}
          options={[
            ...[1, 2, 5, 10, 30].map((m) => ({ value: String(m), label: m === 1 ? "After 1 minute" : `After ${m} minutes` })),
            ...([0, 1, 2, 5, 10, 30].includes(v.idleStopMinutes) ? [] : [{ value: String(v.idleStopMinutes), label: `After ${v.idleStopMinutes} minutes` }]),
            { value: "0", label: "Never" },
          ]}
        />
      </Field>
      <Toggle
        label="Save everything I dictate to the library"
        hint="Also when a session is cancelled or stops because of a problem."
        checked={v.saveHistory}
        onChange={(x) => update((s) => void (s.voice.saveHistory = x))}
      />
      <Toggle
        label="Show floating widget while dictating"
        hint="A small always-on-top bar that never takes focus from your app."
        checked={v.widgetEnabled}
        onChange={(x) => update((s) => void (s.voice.widgetEnabled = x))}
      />
      <WidgetSize />
    </Card>
  );
});
