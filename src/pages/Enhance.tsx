import { useEffect, useState } from "react";
import { Check, Sparkles } from "lucide-react";
import { Copy } from "../components/Icon";
import { api, errorMessage, type Preset, type TranscriptSummary } from "../lib/tauri";
import { providerName, wordCount } from "../lib/formatting";
import { modelFor, taskState, usable } from "../lib/providerState";
import { useStore } from "../store";
import { Badge, Button, Card, Field, PageHeader, Select } from "../components/ui";

const PRESETS: Array<{ value: Preset; label: string }> = [
  { value: "grammar", label: "Correct grammar and misheard words" },
  { value: "cleanup", label: "Clean up, keep my wording" },
  { value: "translate", label: "Translate" },
  { value: "englishLetters", label: "Write in English letters" },
  { value: "ownScript", label: "Write in the original script" },
  { value: "removeFillers", label: "Remove filler words" },
  { value: "paragraphs", label: "Split into paragraphs" },
  { value: "professional", label: "Professional tone" },
  { value: "formal", label: "Formal tone" },
  { value: "casual", label: "Casual tone" },
  { value: "notes", label: "Turn into notes" },
  { value: "email", label: "Turn into an email" },
  { value: "summary", label: "Summarise" },
  { value: "actionItems", label: "Extract action items" },
  { value: "custom", label: "Custom instruction" },
];

/** Starting points: a click fills the box, where they can be changed. */
const EXAMPLES: Array<[string, string]> = [
  ["Professional English", "Write this in fluent, professional English, as an articulate native speaker would say it."],
  ["Polite message", "Turn this into a short, polite message I can send to my manager."],
  ["Simple words", "Rewrite this in simple words and short sentences that anybody understands."],
  ["Social post", "Turn this into an engaging social media post."],
];

export default function Enhance() {
  const settings = useStore((s) => s.settings)!;
  const providers = useStore((s) => s.providers);
  const openId = useStore((s) => s.libraryOpenId);
  const toast = useStore((s) => s.toast);
  const go = useStore((s) => s.go);
  const [transcripts, setTranscripts] = useState<TranscriptSummary[]>([]);
  const [sourceId, setSourceId] = useState<string>(openId ?? "");
  const [input, setInput] = useState("");
  const [preset, setPreset] = useState<Preset>("grammar");
  const [custom, setCustom] = useState("");
  const languages = useStore((s) => s.appInfo?.languages) ?? [];
  const [target, setTarget] = useState(settings.voice.translateTo || "en");
  const [result, setResult] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [seconds, setSeconds] = useState(0);
  const [done, setDone] = useState<{ model: string; ms: number } | null>(null);
  const [accepted, setAccepted] = useState(false);

  const provider = settings.ai.enhanceProvider;
  const model = modelFor(settings.ai, provider, "text");
  const ready = settings.ai.enhancementEnabled && usable(taskState(providers, null, settings.ai, "text"));

  useEffect(() => {
    api.listTranscripts({ limit: 100, sort: "newest" }).then(setTranscripts).catch(() => {});
  }, []);
  useEffect(() => {
    setResult(null);
    setAccepted(false);
    if (!sourceId) return;
    api
      .getTranscript(sourceId)
      .then((t) => setInput(t.originalText))
      .catch((e) => toast("error", errorMessage(e)));
  }, [sourceId, toast]);

  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setSeconds(0);
    const t = window.setInterval(() => setSeconds(Math.round((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, [busy]);

  const run = async () => {
    setBusy(true);
    setDone(null);
    setResult(null);
    setAccepted(false);
    try {
      const r = await api.enhanceText(input, preset, preset === "custom" ? custom : preset === "translate" ? target : undefined);
      setResult(r.text);
      setDone({ model: r.model, ms: r.ms });
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="page wide">
      <PageHeader
        title="AI Enhancement"
        subtitle="Clean up or reshape a transcript with an AI model. The original is always kept; nothing is saved until you accept."
        actions={
          ready ? (
            <>
              <Badge tone="outline">
                {providerName(provider)} · {model}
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
          <Sparkles size={18} />
          <div>
            <strong>{settings.ai.enhancementEnabled ? "Choose a connected provider and a text model." : "AI enhancement is turned off."}</strong>
            <div className="row">
              <Button size="sm" variant="primary" onClick={() => go("providers")}>
                Open AI Providers
              </Button>
            </div>
          </div>
        </div>
      )}

      <Card>
        <div className="grid-2">
          <Field label="Transcript">
            <Select
              ariaLabel="Transcript"
              value={sourceId}
              onChange={setSourceId}
              options={[{ value: "", label: "Paste or type text instead" }, ...transcripts.map((t) => ({ value: t.id, label: t.title }))]}
            />
          </Field>
          <Field label="What to do">
            <Select ariaLabel="Preset" value={preset} onChange={setPreset} options={PRESETS} />
          </Field>
        </div>
        {preset === "translate" && (
          <Field label="Translate into">
            <Select ariaLabel="Translate into" value={target} onChange={setTarget} options={languages.map((l) => ({ value: l.code, label: l.name }))} />
          </Field>
        )}
        {preset === "custom" && (
          <Field label="Your instruction" hint="Say in your own words, in any language, what the text should become.">
            <textarea className="textarea" rows={3} maxLength={4000} value={custom} onChange={(e) => setCustom(e.target.value)} placeholder="For example: turn this into professional English" aria-label="Your instruction" />
            <div className="caps">
              {EXAMPLES.map(([label, text]) => (
                <button key={label} type="button" className="chip" onClick={() => setCustom(text)}>
                  {label}
                </button>
              ))}
            </div>
          </Field>
        )}
        <div className="compare">
          <Field label={`Original · ${wordCount(input)} words`}>
            <textarea className="textarea" value={input} onChange={(e) => setInput(e.target.value)} placeholder="Text to enhance" aria-label="Original text" />
          </Field>
          <Field label={result != null ? `Result · ${wordCount(result)} words` : "Result"}>
            <textarea
              className="textarea result-box"
              value={result ?? ""}
              onChange={(e) => setResult(e.target.value)}
              placeholder={busy ? `Working… ${seconds} s` : "The enhanced text appears here for review."}
              aria-label="Enhanced text"
              readOnly={result == null}
            />
          </Field>
        </div>
        <div className="row">
          <Button variant="primary" icon={<Sparkles size={16} />} busy={busy} disabled={!ready || !input.trim() || (preset === "custom" && !custom.trim())} onClick={run}>
            Enhance
          </Button>
          {result != null && (
            <>
              <Button icon={<Copy size={15} />} onClick={() => api.copyText(result).then(() => toast("success", "Copied"))}>
                Copy result
              </Button>
              {sourceId && (
                <Button
                  icon={<Check size={15} />}
                  disabled={accepted || !result.trim()}
                  onClick={async () => {
                    try {
                      await api.acceptEnhanced(sourceId, result);
                      setAccepted(true);
                      toast("success", "Saved as the enhanced version. The original is kept.");
                    } catch (e) {
                      toast("error", errorMessage(e));
                    }
                  }}
                >
                  {accepted ? "Saved" : "Accept and save to transcript"}
                </Button>
              )}
              <Button variant="ghost" onClick={() => setResult(null)}>
                Discard
              </Button>
            </>
          )}
          <span className="spacer" />
          {done && result != null && (
            <span className="hint">
              Done in {(done.ms / 1000).toFixed(1)} s with {done.model}
              {done.model !== model && `, because ${model} was slow or busy`}.
            </span>
          )}
          <span className="hint">Only the text above is sent to {providerName(provider)}.</span>
        </div>
      </Card>
    </div>
  );
}
