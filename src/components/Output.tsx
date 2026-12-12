// What becomes of the spoken words: which engine, which language, which letters, and what the app has learned.
import { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { GraduationCap, Languages, Plus, X } from "lucide-react";
import { api, errorMessage, type Learned, type ModelUse, type TaskProvider } from "../lib/tauri";
import { hintCodes, languageName, providerName } from "../lib/formatting";
import { supports } from "../lib/catalogue";
import { providerFor, taskState, usable } from "../lib/providerState";
import { useStore } from "../store";
import { Button, Card, Field, Segmented, Select, Toggle } from "./ui";

/** Switches a task between the cloud providers and the offline models. Nothing has to be removed for that. */
export function EngineSelect({ use }: { use: ModelUse }) {
  const settings = useStore((s) => s.settings)!;
  const providers = useStore((s) => s.providers);
  const registry = useStore((s) => s.registry);
  const local = useStore((s) => s.local);
  const update = useStore((s) => s.updateSettings);
  const value = providerFor(settings.ai, use);
  const options = registry
    .filter((p) => supports(p, use))
    .map((p) => {
      const ready = usable(taskState(providers, local, settings.ai, use, p.id));
      const name = p.id === "local" ? "Offline, on this PC" : providerName(p.id);
      const missing = p.id === "local" ? "download a model first" : "connect it first";
      return { value: p.id as TaskProvider, label: ready ? name : `${name} (${missing})`, disabled: !ready };
    });
  return (
    <Field label="Transcribe with" hint={value === "local" ? "Choose a cloud provider here to switch back. The offline model stays on this PC." : "Switch to offline and back at any time."}>
      <Select
        ariaLabel="Transcribe with"
        value={value}
        onChange={(v) => update((s) => void (s.ai[use === "live" ? "liveProvider" : "fileProvider"] = v))}
        options={[...(value ? [] : [{ value: "" as TaskProvider, label: "Not chosen", disabled: true }]), ...options]}
      />
    </Field>
  );
}

/** Translation and script, for voice typing (`voice`) or for files (`media`). */
export function OutputFields({ scope }: { scope: "voice" | "media" }) {
  const settings = useStore((s) => s.settings)!;
  const languages = useStore((s) => s.appInfo?.languages) ?? [];
  const update = useStore((s) => s.updateSettings);
  const { translateTo, script } = settings[scope];
  const offline = (scope === "voice" ? settings.ai.liveProvider : settings.ai.fileProvider) === "local";
  const target = languages.find((l) => l.code === translateTo);
  const blocked = !!translateTo && (offline || !settings.ai.enhancementEnabled);
  return (
    <>
      <Field
        label="Translate into"
        error={blocked ? (offline ? "Offline models cannot translate. Choose a cloud provider, or do not translate." : "Turn on AI text enhancement under AI Providers to translate.") : null}
        hint={target ? `Speak any language. ${scope === "voice" ? "The text is typed" : "The transcript is written"} in ${target.name}; the Library keeps the original too.` : "Off: the text stays in the language you speak."}
      >
        <Select
          ariaLabel="Translate into"
          value={translateTo}
          onChange={(v) => update((s) => void (s[scope].translateTo = v))}
          options={[{ value: "", label: "Do not translate" }, ...languages.map((l) => ({ value: l.code, label: l.name }))]}
        />
      </Field>
      <Field
        label="Write in"
        hint={
          script === "latin"
            ? target?.latin
              ? `${target.name} uses these letters anyway.`
              : offline
                ? "Example: Main abhi so raha hun. Offline, this works for Indian languages only."
                : "Example: Main abhi so raha hun."
            : "Example: मैं अभी सो रहा हूँ।"
        }
      >
        <Segmented
          ariaLabel="Write in"
          value={script}
          onChange={(v) => update((s) => void (s[scope].script = v))}
          options={[
            { value: "native", label: "Original script" },
            { value: "latin", label: "English letters" },
          ]}
        />
      </Field>
    </>
  );
}

/** Offers the languages heard most as hints for the recogniser. The user decides. */
export function LanguageSuggestion() {
  const language = useStore((s) => s.settings!.voice.language);
  const update = useStore((s) => s.updateSettings);
  const version = useStore((s) => s.libraryVersion);
  const [usual, setUsual] = useState<string[]>([]);
  useEffect(() => {
    api
      .getLearned()
      .then((l) => setUsual(l.languages.filter((x) => !x.hidden && x.count >= 3).slice(0, 4).map((x) => x.value)))
      .catch(() => {});
  }, [version]);
  const codes = hintCodes(usual);
  if (language || usual.length === 0) return null;
  return (
    <div className="notice info">
      <Languages size={17} aria-hidden />
      <div>
        <p>You usually speak {usual.map(languageName).join(", ")}. Naming your languages helps the provider recognise them, above all when you switch.</p>
        <div className="row">
          <Button size="sm" onClick={() => update((s) => void (s.voice.language = codes))}>
            Use these languages
          </Button>
        </div>
      </div>
    </div>
  );
}

const SHOWN = 8;

/** Everything the app has learned, with a way to change or forget each part. */
export function LearnedCard() {
  const on = useStore((s) => s.settings!.voice.learn);
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const version = useStore((s) => s.libraryVersion);
  const [learned, setLearned] = useState<Learned | null>(null);
  const [heard, setHeard] = useState("");
  const [meant, setMeant] = useState("");
  const [all, setAll] = useState(false);

  useEffect(() => {
    api.getLearned().then(setLearned).catch(() => {});
  }, [version]);

  const run = async (change: Promise<Learned>) => {
    try {
      setLearned(await change);
      return true;
    } catch (e) {
      toast("error", errorMessage(e));
      return false;
    }
  };
  const corrections = learned?.corrections ?? [];
  const names = (learned?.names ?? []).filter((n) => !n.hidden && n.count >= 3);
  const languages = (learned?.languages ?? []).filter((n) => !n.hidden);
  const empty = !corrections.length && !names.length && !languages.length;

  return (
    <Card
      id="learning"
      title={
        <>
          <GraduationCap size={17} aria-hidden /> What Voiscrption has learned from you
        </>
      }
      description="Correct a misheard word in the Library and save: Voiscrption remembers it. It also notes the names and languages you use often. This stays on this PC; a short list goes along with your speech or text to the provider you chose, so that it understands you better."
      actions={
        empty ? null : (
          <Button
            size="sm"
            variant="ghost"
            onClick={async () => {
              if (await ask("Forget all learned corrections, names and languages? Your transcripts stay.", { title: "Forget everything", kind: "warning", okLabel: "Forget", cancelLabel: "Keep" })) run(api.clearLearned());
            }}
          >
            Forget everything
          </Button>
        )
      }
    >
      <Toggle label="Learn from my corrections and dictations" hint="Off: nothing new is learned. What is listed here is still used." checked={on} onChange={(v) => update((s) => void (s.voice.learn = v))} />

      <div className="stack">
        <h3>Corrections</h3>
        {corrections.length === 0 ? (
          <p className="hint">None yet. You can also add one here.</p>
        ) : (
          <ul className="learned-list">
            {(all ? corrections : corrections.slice(0, SHOWN)).map((c) => (
              <li key={`${c.heard}→${c.meant}`}>
                <span className="wrap-any">
                  <s className="muted">{c.heard}</s> → <strong>{c.meant}</strong>
                </span>
                <span className="spacer" />
                <label className="check" title="On: replaced every time, also offline. Off: replaced only where the sentence makes sense with it.">
                  <input type="checkbox" checked={c.always} onChange={(e) => run(api.setCorrection(c.heard, c.meant, e.target.checked))} /> Always
                </label>
                <button type="button" className="icon-btn" aria-label={`Forget ${c.heard} to ${c.meant}`} title="Forget" onClick={() => run(api.forgetLearned("correction", c.heard, c.meant))}>
                  <X size={15} />
                </button>
              </li>
            ))}
          </ul>
        )}
        {corrections.length > SHOWN && (
          <div className="row">
            <Button size="sm" variant="ghost" aria-expanded={all} onClick={() => setAll(!all)}>
              {all ? "Show fewer" : `Show all ${corrections.length}`}
            </Button>
          </div>
        )}
        <form
          className="row"
          onSubmit={async (e) => {
            e.preventDefault();
            if (await run(api.setCorrection(heard.trim(), meant.trim(), true))) {
              setHeard("");
              setMeant("");
            }
          }}
        >
          <input className="input" style={{ flex: "1 1 150px" }} placeholder="It writes" aria-label="Word as it is written now" maxLength={80} value={heard} onChange={(e) => setHeard(e.target.value)} />
          <input className="input" style={{ flex: "1 1 150px" }} placeholder="I mean" aria-label="Word you mean" maxLength={80} value={meant} onChange={(e) => setMeant(e.target.value)} />
          <button type="submit" className="btn btn-secondary btn-md" disabled={!heard.trim() || !meant.trim()}>
            <Plus size={15} aria-hidden />
            <span>Add</span>
          </button>
        </form>
      </div>

      {(names.length > 0 || languages.length > 0) && (
        <div className="grid-2">
          <ChipList title="Names and terms" items={names.map((n) => ({ value: n.value, label: n.value }))} onForget={(v) => run(api.forgetLearned("name", v))} empty="A name counts after three dictations." />
          <ChipList title="Languages you speak" items={languages.map((l) => ({ value: l.value, label: `${languageName(l.value)} · ${l.count}` }))} onForget={(v) => run(api.forgetLearned("language", v))} empty="None yet." />
        </div>
      )}
    </Card>
  );
}

function ChipList({ title, items, empty, onForget }: { title: string; items: Array<{ value: string; label: string }>; empty: string; onForget: (v: string) => void }) {
  return (
    <div className="stack">
      <h3>{title}</h3>
      {items.length === 0 ? (
        <p className="hint">{empty}</p>
      ) : (
        <div className="caps">
          {items.slice(0, 40).map((i) => (
            <button key={i.value} type="button" className="chip" title="Forget" aria-label={`Forget ${i.label}`} onClick={() => onForget(i.value)}>
              {i.label} <X size={12} aria-hidden />
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
