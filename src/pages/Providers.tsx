import { useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { CircleAlert, CircleCheck, CircleDashed, KeyRound, ShieldCheck } from "lucide-react";
import { api, errorMessage, type AppSettings, type ModelInfo, type ProviderId, type TranscriptionProvider } from "../lib/tauri";
import { apiKeySchema, modelIdSchema } from "../lib/validation";
import { formatDate } from "../lib/formatting";
import { providerState } from "../lib/providerState";
import { hasKey, useStore } from "../store";
import { Badge, Button, Card, Field, PageHeader, Select, Toggle } from "../components/ui";

const INFO: Record<ProviderId, { name: string; roles: string; keyHint: string }> = {
  openai: { name: "OpenAI", roles: "Voice typing, file transcription, text enhancement", keyHint: "Create a key at platform.openai.com > API keys." },
  gemini: { name: "Google Gemini", roles: "Voice typing, file transcription, text enhancement", keyHint: "Create a key in Google AI Studio > Get API key." },
  anthropic: { name: "Anthropic Claude", roles: "Text enhancement only (Claude does not transcribe audio)", keyHint: "Create a key at console.anthropic.com > API keys." },
};

type Models = Partial<Record<ProviderId, ModelInfo[]>>;

function KeyCard({ id }: { id: ProviderId }) {
  const providers = useStore((s) => s.providers);
  const refresh = useStore((s) => s.refreshProviders);
  const toast = useStore((s) => s.toast);
  const [key, setKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"save" | "test" | "remove" | null>(null);
  const present = hasKey(providers, id);
  const status = providerState(providers, id);
  const last = providers.find((p) => p.provider === id)?.lastTest ?? null;

  const test = async () => {
    setBusy("test");
    setError(null);
    try {
      await api.testProvider(id);
      toast("success", `${INFO[id].name}: connection works.`);
    } catch {
      // The failure is recorded by the backend and shown on the card below.
    } finally {
      await refresh();
      setBusy(null);
    }
  };

  return (
    <Card
      title={
        <span className="row">
          <KeyRound size={16} /> {INFO[id].name}
        </span>
      }
      actions={present ? <Badge tone={status.tone}>{status.label}</Badge> : <Badge tone="outline">No key</Badge>}
    >
      <p className="muted">{INFO[id].roles}</p>
      <Field label={present ? "Replace API key" : "API key"} hint={INFO[id].keyHint} error={error}>
        <div className="row" style={{ flexWrap: "nowrap" }}>
          <input
            className="input"
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder={present ? "•••••••• (saved; paste a new key to replace)" : "Paste your API key"}
            aria-label={`${INFO[id].name} API key`}
            value={key}
            onChange={(e) => setKey(e.target.value)}
          />
          <Button
            variant="primary"
            busy={busy === "save"}
            disabled={!key}
            onClick={async () => {
              const r = apiKeySchema.safeParse(key);
              if (!r.success) return setError(r.error.issues[0].message);
              setBusy("save");
              setError(null);
              try {
                await api.saveApiKey(id, r.data);
                setKey("");
                await refresh();
                setBusy(null);
                await test();
              } catch (e) {
                setError(errorMessage(e));
                setBusy(null);
              }
            }}
          >
            Save
          </Button>
        </div>
      </Field>
      {present && (
        <div className="row">
          <Button busy={busy === "test"} onClick={test}>
            Test connection
          </Button>
          <Button
            variant="danger"
            busy={busy === "remove"}
            onClick={async () => {
              if (!(await ask(`Remove the ${INFO[id].name} API key from this PC?`, { title: "Remove key", kind: "warning", okLabel: "Remove", cancelLabel: "Keep" }))) return;
              setBusy("remove");
              try {
                await api.removeApiKey(id);
                await refresh();
              } catch (e) {
                toast("error", errorMessage(e));
              } finally {
                setBusy(null);
              }
            }}
          >
            Remove key
          </Button>
        </div>
      )}
      {present && (
        <div className={`test-line ${last ? (last.ok ? "ok" : "bad") : ""}`} role="status">
          {!last ? (
            <>
              <CircleDashed size={15} aria-hidden /> Not tested yet. Testing lists models and does not transcribe anything.
            </>
          ) : last.ok ? (
            <>
              <CircleCheck size={15} aria-hidden /> Connection tested {formatDate(last.at)} · {last.models.length} models listed
            </>
          ) : (
            <>
              <CircleAlert size={15} aria-hidden /> Last test failed {formatDate(last.at)}: {last.message ?? "unknown error"}
            </>
          )}
        </div>
      )}
    </Card>
  );
}

function ModelInput({ label, value, onSave, options, hint }: { label: string; value: string; onSave: (v: string) => void; options: string[]; hint?: string }) {
  const [v, setV] = useState(value);
  const [error, setError] = useState<string | null>(null);
  const listId = `models-${label.replace(/\W/g, "")}`;
  return (
    <Field label={label} hint={hint} error={error}>
      <input
        className="input mono"
        list={listId}
        value={v}
        placeholder={options.length ? "Choose or type a model ID" : "Test the connection to list models, or type an ID"}
        onChange={(e) => setV(e.target.value)}
        onBlur={() => {
          const r = modelIdSchema.safeParse(v);
          if (!r.success) return setError(r.error.issues[0].message);
          setError(null);
          if (r.data !== value) onSave(r.data);
        }}
      />
      <datalist id={listId}>
        {options.map((o) => (
          <option key={o} value={o} />
        ))}
      </datalist>
    </Field>
  );
}

export default function Providers() {
  const settings = useStore((s) => s.settings)!;
  const providers = useStore((s) => s.providers);
  const update = useStore((s) => s.updateSettings);
  // Model lists come from the last successful connection test (stored on this PC, no network call).
  const models: Models = Object.fromEntries(providers.filter((p) => p.lastTest?.ok).map((p) => [p.provider, p.lastTest!.models]));

  const opts = (p: ProviderId, use: "live" | "file" | "text") => (models[p] ?? []).filter((m) => m.uses.includes(use)).map((m) => m.id);
  const providerOptions = (ids: ProviderId[]) => [
    { value: "", label: "Not selected" },
    ...ids.map((p) => ({ value: p, label: `${INFO[p].name}${hasKey(providers, p) ? "" : " (no key)"}`, disabled: !hasKey(providers, p) })),
  ];
  const setModel = (k: keyof AppSettings["ai"]["models"]) => (v: string) => update((s) => void (s.ai.models[k] = v));

  return (
    <div className="page">
      <PageHeader title="AI Providers" subtitle="Bring your own API keys. You pay the provider directly for what you use." />

      <div className="notice info">
        <ShieldCheck size={18} />
        <p>
          Keys are stored in Windows Credential Manager under your Windows account, never in the app database, settings or logs. They are only sent to the provider they belong to. Audio is sent only when you start voice typing or a transcription.
        </p>
      </div>

      <div className="grid-3">
        {(["openai", "gemini", "anthropic"] as ProviderId[]).map((id) => (
          <KeyCard key={id} id={id} />
        ))}
      </div>

      <Card title="Voice typing (live)">
        <div className="grid-2">
          <Field label="Provider">
            <Select value={settings.ai.liveProvider} onChange={(v) => update((s) => void (s.ai.liveProvider = v as TranscriptionProvider))} options={providerOptions(["openai", "gemini"])} ariaLabel="Live provider" />
          </Field>
          {settings.ai.liveProvider === "openai" && (
            <ModelInput label="OpenAI live model" value={settings.ai.models.openaiLive} onSave={setModel("openaiLive")} options={opts("openai", "live")} hint="Default: gpt-live-transcribe (Realtime API, transcription session)." />
          )}
          {settings.ai.liveProvider === "gemini" && (
            <ModelInput label="Gemini live model" value={settings.ai.models.geminiLive} onSave={setModel("geminiLive")} options={opts("gemini", "live")} hint="Default: gemini-transcribe-live-1 (Live API)." />
          )}
        </div>
        {settings.ai.liveProvider === "openai" && (
          <Field label="Speed vs accuracy" hint="Lower delay shows words sooner; higher delay can be more accurate.">
            <Select
              ariaLabel="OpenAI live delay"
              value={settings.ai.openaiLiveDelay}
              onChange={(v) => update((s) => void (s.ai.openaiLiveDelay = v))}
              options={[
                { value: "minimal", label: "Minimal delay" },
                { value: "low", label: "Low" },
                { value: "medium", label: "Medium" },
                { value: "high", label: "High" },
                { value: "xhigh", label: "Highest accuracy" },
              ]}
            />
          </Field>
        )}
      </Card>

      <Card title="File and recording transcription">
        <div className="grid-2">
          <Field label="Provider">
            <Select value={settings.ai.fileProvider} onChange={(v) => update((s) => void (s.ai.fileProvider = v as TranscriptionProvider))} options={providerOptions(["openai", "gemini"])} ariaLabel="File provider" />
          </Field>
          {settings.ai.fileProvider === "openai" && (
            <ModelInput
              label="OpenAI file model"
              value={settings.ai.models.openaiFile}
              onSave={setModel("openaiFile")}
              options={opts("openai", "file")}
              hint="gpt-transcribe is recommended. whisper-1 returns timestamps (needed for SRT/VTT) but is deprecated."
            />
          )}
          {settings.ai.fileProvider === "gemini" && (
            <ModelInput
              label="Gemini file model"
              value={settings.ai.models.geminiFile}
              onSave={setModel("geminiFile")}
              options={opts("gemini", "file")}
              hint="Choose a model from the list after testing your key. Gemini returns text only, so subtitle export is unavailable."
            />
          )}
        </div>
        <Toggle
          label="Delete temporary audio after transcription"
          hint="Converted audio parts are kept only while a job runs, then removed."
          checked={settings.ai.deleteTempAudio}
          onChange={(v) => update((s) => void (s.ai.deleteTempAudio = v))}
        />
      </Card>

      <Card title="Text enhancement">
        <Toggle
          label="Enable AI text enhancement"
          hint="Sends transcript text (never audio) to the selected provider when you ask for it."
          checked={settings.ai.enhancementEnabled}
          onChange={(v) => update((s) => void (s.ai.enhancementEnabled = v))}
        />
        <div className="grid-2">
          <Field label="Provider">
            <Select value={settings.ai.enhanceProvider} onChange={(v) => update((s) => void (s.ai.enhanceProvider = v as ProviderId | ""))} options={providerOptions(["anthropic", "openai", "gemini"])} ariaLabel="Enhancement provider" />
          </Field>
          {settings.ai.enhanceProvider === "anthropic" && (
            <ModelInput label="Claude model" value={settings.ai.models.claudeText} onSave={setModel("claudeText")} options={opts("anthropic", "text")} hint="Default: claude-opus-5-5." />
          )}
          {settings.ai.enhanceProvider === "openai" && <ModelInput label="OpenAI text model" value={settings.ai.models.openaiText} onSave={setModel("openaiText")} options={opts("openai", "text")} />}
          {settings.ai.enhanceProvider === "gemini" && <ModelInput label="Gemini text model" value={settings.ai.models.geminiText} onSave={setModel("geminiText")} options={opts("gemini", "text")} />}
        </div>
      </Card>
    </div>
  );
}
