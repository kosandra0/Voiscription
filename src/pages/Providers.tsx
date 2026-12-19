import { useState } from "react";
import { HERE, isAndroid } from "../lib/platform";
import { HardDrive, ShieldCheck } from "lucide-react";
import { CloudIcon as Cloud, Search } from "../components/Icon";
import type { ModelUse, RegistryProvider, TaskProvider } from "../lib/tauri";
import { buildModels, CAPABILITY_LABELS, FILTERS, filterProviders, isConnected, supports, type Filter, type View } from "../lib/catalogue";
import { modelFor, providerFor, taskState } from "../lib/providerState";
import { useStore } from "../store";
import { Badge, Button, Card, Empty, Field, PageHeader, Segmented, Select, Toggle } from "../components/ui";
import { CopyDiagnosticsButton, Disclosure, LiveTestButton, ProviderCard } from "../components/ProviderCard";
import { LocalModels } from "../components/LocalModels";
import { ModelPicker } from "../components/ModelPicker";

const TASKS: Array<{ use: ModelUse; title: string }> = [
  { use: "live", title: "Voice typing" },
  { use: "file", title: "Files and recordings" },
  { use: "text", title: "Text enhancement" },
];

/** Provider, model and status for one task. */
function TaskRow({ use, title, onPick }: { use: ModelUse; title: string; onPick: (p: RegistryProvider, use: ModelUse) => void }) {
  const { settings, providers, local, registry, updateSettings: update } = useStore();
  const ai = settings!.ai;
  const id = providerFor(ai, use);
  const p = registry.find((x) => x.id === id);
  const state = taskState(providers, local, ai, use);
  const model = modelFor(ai, id, use);
  const known = p && buildModels(p, null, use).rows.find((m) => m.id === model);
  const modelName = known?.name || model;

  const setProvider = (v: TaskProvider) =>
    update((s) => {
      if (use === "live") s.ai.liveProvider = v;
      else if (use === "file") s.ai.fileProvider = v;
      else s.ai.enhanceProvider = v;
    });

  return (
    <div className="task-row">
      <div className="row">
        <h3>{title}</h3>
        <span className="spacer" />
        <Badge tone={state.tone}>{state.label}</Badge>
      </div>
      <div className="grid-2">
        <Field label="Provider">
          <Select
            ariaLabel={`${title} provider`}
            value={id}
            onChange={setProvider}
            options={[
              { value: "", label: "Not selected" },
              ...registry
                .filter((x) => supports(x, use))
                .map((x) => {
                  const ok = isConnected(x, providers, local);
                  return { value: x.id as TaskProvider, label: `${x.name}${ok ? "" : x.auth === "none" ? " (download a model first)" : " (connect it first)"}`, disabled: !ok };
                }),
            ]}
          />
        </Field>
        {id === "local" ? (
          <Field label="Model">
            <Select
              ariaLabel={`${title} model`}
              value={ai.localModel}
              onChange={(v) => update((s) => void (s.ai.localModel = v))}
              options={(local?.models ?? []).filter((m) => m.installed).map((m) => ({ value: m.id, label: m.name }))}
            />
          </Field>
        ) : (
          p && (
            <Field label="Model">
              <button type="button" className="shortcut-input" aria-haspopup="dialog" aria-label={`${title} model: ${modelName || "not chosen"}. Change`} onClick={() => onPick(p, use)}>
                <span className="ellipsis">{modelName || "Choose a model"}</span>
                <span className="spacer" />
                <span className="hint">Change</span>
              </button>
            </Field>
          )
        )}
      </div>
      {use === "live" && id === "openai" && (
        <Field label="Speed and accuracy" hint="Lower delay shows words sooner; higher delay can be more accurate.">
          <Select
            ariaLabel="OpenAI live delay"
            value={ai.openaiLiveDelay}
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
      {p && model && id !== "local" && !known && <p className="hint">This model is not in the app's checked list. Its price and its fit for this task are not known; see the provider's pricing page.</p>}
      {p && <Disclosure p={p} />}
      {use === "live" && p && p.auth !== "none" && (
        <div className="row">
          <LiveTestButton provider={p.id} size="sm" />
          <CopyDiagnosticsButton />
        </div>
      )}
    </div>
  );
}

export default function Providers() {
  const { settings, providers, registry, local, updateSettings: update } = useStore();
  const [view, setView] = useState<View>("all");
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState<ReadonlySet<Filter>>(new Set());
  const [picker, setPicker] = useState<{ p: RegistryProvider; use: ModelUse } | null>(null);
  const ai = settings!.ai;
  const installed = !!local?.engineInstalled && local.models.some((m) => m.installed);
  const allLocal = ai.liveProvider === "local" && ai.fileProvider === "local";
  const shown = filterProviders(registry, { view, query, filters, providers, local });

  const toggleFilter = (f: Filter) => {
    const next = new Set(filters);
    if (!next.delete(f)) next.add(f);
    setFilters(next);
  };
  const clear = () => {
    setView("all");
    setQuery("");
    setFilters(new Set());
  };
  const jump = (id: string) => document.getElementById(id)?.scrollIntoView({ block: "start" });
  const pick = (p: RegistryProvider, use: ModelUse) => setPicker({ p, use });

  return (
    <div className="page">
      <PageHeader title="AI Providers & Models" subtitle={isAndroid ? "Connect a provider with your own key." : `Connect a provider with your own key, or transcribe on ${HERE} without one.`} />

      <div className={isAndroid ? undefined : "grid-2"}>
        {!isAndroid && <Card className="tile">
          <div className="row nowrap">
            <div className="tile-icon">
              <HardDrive size={19} aria-hidden />
            </div>
            <h2>Use local transcription</h2>
          </div>
          <p className="muted">No API key, works offline. Download one speech model; audio never leaves {HERE}.</p>
          <div className="row">
            {installed && !allLocal ? (
              <Button
                variant="primary"
                onClick={() =>
                  update((s) => {
                    s.ai.liveProvider = "local";
                    s.ai.fileProvider = "local";
                  })
                }
              >
                Use for voice typing and files
              </Button>
            ) : (
              <Button variant={installed ? "secondary" : "primary"} onClick={() => jump("local-models")}>
                {installed ? "Manage speech models" : "Choose a speech model"}
              </Button>
            )}
            {allLocal && installed && <Badge tone="good">In use</Badge>}
          </div>
        </Card>}
        <Card className="tile">
          <div className="row nowrap">
            <div className="tile-icon">
              <Cloud size={19} aria-hidden />
            </div>
            <h2>Connect a cloud provider</h2>
          </div>
          <p className="muted">Free tiers and paid models. Most need an account and an API key. A ChatGPT plan can correct and translate after a sign-in, but OpenAI does not let it take audio. Claude and Gemini app plans cannot be used in other apps; an API key can.</p>
          <div className="row">
            <Button onClick={() => jump("catalogue")}>See providers</Button>
          </div>
        </Card>
      </div>

      <Card title="Models in use" description="What the app uses for each task. It never switches to another provider by itself. When a Gemini model is at its limit, another Gemini model goes on, and the file queue says so.">
        {TASKS.map((t) => (
          <TaskRow key={t.use} {...t} onPick={pick} />
        ))}
        <div className="divider" />
        <Toggle
          label="Enable AI text enhancement"
          hint="Sends transcript text (never audio) to the selected provider when you ask for it."
          checked={ai.enhancementEnabled}
          onChange={(v) => update((s) => void (s.ai.enhancementEnabled = v))}
        />
        <Toggle
          label="Delete temporary audio after transcription"
          hint="Converted audio parts are kept only while a job runs, then removed."
          checked={ai.deleteTempAudio}
          onChange={(v) => update((s) => void (s.ai.deleteTempAudio = v))}
        />
      </Card>

      {!isAndroid && <LocalModels />}

      <section className="stack" id="catalogue" aria-label="Providers" style={{ scrollMarginTop: 16 }}>
        <div className="row">
          <h2>Providers</h2>
          <span className="spacer" />
          <span className="hint" role="status">
            {shown.length} shown
          </span>
        </div>
        <div className="row">
          <Segmented
            ariaLabel="Show providers"
            value={view}
            onChange={setView}
            options={[
              { value: "all", label: "All providers" },
              { value: "free", label: "Free & local" },
              { value: "connected", label: "Connected" },
            ]}
          />
          <label className="input-icon" style={{ flex: "1 1 220px" }}>
            <Search size={15} aria-hidden />
            <input className="input" type="search" placeholder="Search providers and models" aria-label="Search providers and models" value={query} onChange={(e) => setQuery(e.target.value)} />
          </label>
        </div>
        <div className="caps" role="group" aria-label="Filter by capability">
          {FILTERS.map((f) => (
            <button key={f.id} type="button" className="chip" aria-pressed={filters.has(f.id)} onClick={() => toggleFilter(f.id)}>
              {f.label}
            </button>
          ))}
        </div>
        {shown.length ? (
          <div className="grid-2 provider-grid">
            {shown.map((p) => (
              <ProviderCard key={p.id} p={p} onPickModel={(use) => pick(p, use)} />
            ))}
          </div>
        ) : (
          <Card>
            <Empty icon={<Search size={22} />} title={view === "connected" && !query && !filters.size ? "Nothing connected yet" : "No provider matches"}>
              <Button size="sm" onClick={clear}>
                Show all providers
              </Button>
            </Empty>
          </Card>
        )}
      </section>

      <div className="notice info">
        <ShieldCheck size={18} aria-hidden />
        <p>
          Keys are stored {isAndroid ? "encrypted by Android on this phone" : "in Windows Credential Manager under your Windows account"}, never in the app database, settings or logs, and are sent only to the provider they belong to. {CAPABILITY_LABELS.liveTranscription} and file
          transcription send audio only after you start them.
        </p>
      </div>

      {picker && <ModelPicker provider={picker.p} use={picker.use} onClose={() => setPicker(null)} />}
    </div>
  );
}
