import { useState } from "react";
import { Check, RefreshCw } from "lucide-react";
import { Search } from "./Icon";
import type { ModelUse, ProviderId, RegistryProvider } from "../lib/tauri";
import { api, errorMessage } from "../lib/tauri";
import { buildModels, CAPABILITY_LABELS, isStale, MODEL_PRICING_LABELS, searchModels, STREAMING_LABELS } from "../lib/catalogue";
import { MODEL_KEYS, modelFor } from "../lib/providerState";
import { bodyModelIdSchema, modelIdSchema } from "../lib/validation";
import { formatDate } from "../lib/formatting";
import { useStore } from "../store";
import { Badge, Button, Field, Modal } from "./ui";

const USE_LABEL = { live: CAPABILITY_LABELS.liveTranscription, file: CAPABILITY_LABELS.fileTranscription, text: CAPABILITY_LABELS.textEnhancement };
/** These put the model in the URL or query, so "/" is not allowed in an ID. */
const URL_MODEL_PROVIDERS = ["openai", "gemini", "anthropic", "chatgpt"];

/** Choose a model of one cloud provider for one use. Only suitable models can be picked; anything else needs its ID typed. */
export function ModelPicker({ provider, use, onClose }: { provider: RegistryProvider; use: ModelUse; onClose: () => void }) {
  const ai = useStore((s) => s.settings)!.ai;
  const status = useStore((s) => s.providers.find((p) => p.provider === provider.id));
  const update = useStore((s) => s.updateSettings);
  const refreshProviders = useStore((s) => s.refreshProviders);
  const current = modelFor(ai, provider.id, use);
  const [query, setQuery] = useState("");
  const [manual, setManual] = useState(current);
  const [error, setError] = useState<string | null>(null);
  const [refreshError, setRefreshError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const test = status?.lastTest;
  const { rows, other } = buildModels(provider, test, use);
  const shown = searchModels(rows, query);

  const choose = async (id: string) => {
    const key = MODEL_KEYS[provider.id as ProviderId]?.[use];
    if (key && (await update((s) => void (s.ai.models[key] = id)))) onClose();
  };
  const refresh = async () => {
    setBusy(true);
    setRefreshError(null);
    try {
      await api.testProvider(provider.id as ProviderId);
    } catch (e) {
      setRefreshError(errorMessage(e));
    } finally {
      await refreshProviders();
      setBusy(false);
    }
  };

  return (
    <Modal title={`${provider.name}: ${USE_LABEL[use].toLowerCase()}`} onClose={onClose}>
      <div className="row nowrap">
        <label className="input-icon" style={{ flex: 1 }}>
          <Search size={15} aria-hidden />
          <input className="input" type="search" placeholder="Search models" aria-label="Search models" value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
        {provider.discovery && status?.hasKey && (
          <Button size="sm" icon={<RefreshCw size={14} />} busy={busy} onClick={refresh}>
            Refresh list
          </Button>
        )}
      </div>
      {provider.discovery && (
        <p className="hint" role="status">
          {test?.ok ? `List refreshed ${formatDate(test.at)}.${isStale(test.at) ? " It is more than a week old; refresh it." : ""}` : status?.hasKey ? "The list has not been checked yet." : provider.auth === "account" ? "Sign in to see the models." : "Save an API key to check the list."}
        </p>
      )}
      {refreshError && (
        <p className="field-error" role="alert">
          {refreshError}
        </p>
      )}
      <ul className="model-list">
        {shown.map((m) => (
          <li key={m.id}>
            <button type="button" className="model-row" disabled={m.status === "unavailable"} aria-pressed={m.id === current} onClick={() => choose(m.id)}>
              <span className="model-name">
                {m.name}
                {m.id === current && (
                  <Badge tone="accent">
                    <Check size={12} aria-hidden /> Selected
                  </Badge>
                )}
              </span>
              <span className="caps">
                <Badge tone="outline">{MODEL_PRICING_LABELS[m.pricing]}</Badge>
                <Badge tone="outline">{STREAMING_LABELS[m.streaming]}</Badge>
                {m.languages && <Badge tone="outline">{m.languages}</Badge>}
                {m.timestamps && <Badge tone="outline">Timestamps</Badge>}
              </span>
              <span className="hint">
                {m.note} {m.reason}
              </span>
              {m.name !== m.id && <span className="mono muted">{m.id}</span>}
            </button>
          </li>
        ))}
        {!shown.length && <li className="muted">{rows.length ? "No model matches your search." : "No models to show. Refresh the list, or enter a model ID below."}</li>}
      </ul>
      {other.length > 0 && (
        <details>
          <summary>Unclassified models ({other.length})</summary>
          <p className="hint">The provider lists these, but this app does not know what they do, so they cannot be picked here.</p>
          <p className="mono muted wrap-any">{other.join(", ")}</p>
        </details>
      )}
      <details>
        <summary>Advanced: enter a model ID</summary>
        <div className="stack" style={{ marginTop: 8 }}>
          <Field label="Model ID" hint={`The model may not support ${USE_LABEL[use].toLowerCase()}, and it may cost money. The app does not check it first.`} error={error}>
            <div className="row nowrap">
              <input className="input mono" aria-label="Model ID" spellCheck={false} value={manual} onChange={(e) => setManual(e.target.value)} />
              <Button
                disabled={!manual.trim()}
                onClick={() => {
                  const r = (URL_MODEL_PROVIDERS.includes(provider.id) ? modelIdSchema : bodyModelIdSchema).safeParse(manual);
                  if (!r.success) return setError(r.error.issues[0].message);
                  setError(null);
                  choose(r.data);
                }}
              >
                Use this ID
              </Button>
            </div>
          </Field>
        </div>
      </details>
    </Modal>
  );
}
