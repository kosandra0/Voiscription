import { useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { Download, HardDrive, Trash2, X } from "lucide-react";
import { api, errorMessage, type LocalModel } from "../lib/tauri";
import { formatBytes, providerName } from "../lib/formatting";
import { supports } from "../lib/catalogue";
import { taskState, usable } from "../lib/providerState";
import { useStore } from "../store";
import { Badge, Button, Card, Field, Modal, Progress } from "./ui";

const PHASE = { engine: "Downloading the speech engine", model: "Downloading the model", unpacking: "Unpacking and checking" } as const;

/** Speech models that run on this PC: confirmed download, progress, cancel, choose and remove. */
export function LocalModels() {
  const local = useStore((s) => s.local);
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const install = useStore((s) => s.installLocal);
  const refresh = useStore((s) => s.refreshLocal);
  const toast = useStore((s) => s.toast);
  const [confirm, setConfirm] = useState<LocalModel | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [showAll, setShowAll] = useState(false);
  const providers = useStore((s) => s.providers);
  const registry = useStore((s) => s.registry);
  if (!local) return null;
  const cloud = registry.filter((p) => p.id !== "local" && supports(p, "live") && usable(taskState(providers, local, settings.ai, "live", p.id)));

  const q = query.trim().toLowerCase();
  const matches = local.models.filter((m) => !q || `${m.name} ${m.languageCode}`.toLowerCase().includes(q));
  // Installed and downloading models first; the long list of other languages opens on request.
  const mine = (m: LocalModel) => m.installed || local.installing?.modelId === m.id;
  const first = matches.filter(mine);
  const rest = matches.filter((m) => !mine(m));
  const shown = q || showAll ? [...first, ...rest] : [...first, ...rest.slice(0, Math.max(0, 3 - first.length))];

  const total = (m: LocalModel) => m.downloadBytes + (local.engineInstalled ? 0 : local.engineDownloadBytes);
  const selected = settings.ai.localModel;
  const usedFor = [settings.ai.liveProvider === "local" && "voice typing", settings.ai.fileProvider === "local" && "files"].filter(Boolean).join(" and ");

  const remove = async (m: LocalModel) => {
    if (!(await ask(`Remove ${m.name} from this PC? You can download it again later.`, { title: "Remove speech model", kind: "warning", okLabel: "Remove", cancelLabel: "Keep" }))) return;
    setRemoving(m.id);
    try {
      await api.removeLocalModel(m.id);
      useStore.setState({ settings: await api.getSettings() });
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      await refresh();
      setRemoving(null);
    }
  };

  return (
    <Card
      id="local-models"
      title={
        <>
          <HardDrive size={16} aria-hidden /> Speech models on this PC
        </>
      }
      description="Free, offline and without an API key. Each model understands one language. Text has no punctuation or capital letters, and cloud models are usually more accurate."
      actions={<Badge tone={local.engineInstalled ? "good" : "outline"}>{local.engineInstalled ? `${local.engineVersion} installed` : "Nothing downloaded yet"}</Badge>}
    >
      {usedFor && cloud.length > 0 && (
        <div className="notice info">
          <HardDrive size={17} aria-hidden />
          <div>
            <p>The offline model is in use for {usedFor}. To go back to a cloud provider, switch here. You do not need to remove the model.</p>
            <div className="row">
              {cloud.map((p) => (
                <Button
                  key={p.id}
                  size="sm"
                  onClick={() =>
                    update((s) => {
                      const id = p.id as typeof s.ai.liveProvider;
                      if (s.ai.liveProvider === "local") s.ai.liveProvider = id;
                      if (s.ai.fileProvider === "local" && supports(p, "file") && usable(taskState(providers, local, s.ai, "file", p.id))) s.ai.fileProvider = id;
                    })
                  }
                >
                  Switch to {providerName(p.id)}
                </Button>
              ))}
            </div>
          </div>
        </div>
      )}
      <Field label="Find a language">
        <input className="input" type="search" placeholder="For example Hindi, Spanish or Telugu" value={query} onChange={(e) => setQuery(e.target.value)} />
      </Field>
      {matches.length === 0 && <p className="muted">There is no offline model for "{query.trim()}". A cloud provider may support it.</p>}
      <ul className="model-list">
        {shown.map((m) => {
          const p = local.installing?.modelId === m.id ? local.installing : null;
          return (
            <li key={m.id} className="model-row static">
              <span className="model-name">
                {m.name}
                {m.installed && m.id === selected && <Badge tone="accent">Selected{usedFor && ` · used for ${usedFor}`}</Badge>}
                {m.loaded && <Badge tone="outline">In memory</Badge>}
              </span>
              <span className="caps">
                <Badge tone="outline">Local / offline</Badge>
                <Badge tone="outline">{m.installed ? `${formatBytes(m.diskBytes)} on disk` : `${formatBytes(total(m))} download`}</Badge>
                <Badge tone="outline">Live, audio and video files</Badge>
                <Badge tone="outline">Timestamps</Badge>
              </span>
              <span className="hint">
                {m.quality} {m.measured}
              </span>
              {p ? (
                <div className="stack">
                  <Progress value={p.total ? p.done / p.total : null} label={`${PHASE[p.phase]}: ${m.name}`} />
                  <div className="row">
                    <span className="hint" role="status">
                      {PHASE[p.phase]}
                      {p.total > 0 && p.phase !== "unpacking" && ` · ${formatBytes(p.done)} of ${formatBytes(p.total)}`}
                    </span>
                    <span className="spacer" />
                    <Button size="sm" icon={<X size={14} />} onClick={() => api.cancelLocalInstall().catch((e) => toast("error", errorMessage(e)))}>
                      Cancel download
                    </Button>
                  </div>
                </div>
              ) : (
                <div className="row">
                  {!m.installed && (
                    <Button size="sm" variant="primary" icon={<Download size={14} />} disabled={!!local.installing} aria-label={`Download ${m.name}`} onClick={() => setConfirm(m)}>
                      Download
                    </Button>
                  )}
                  {m.installed && m.id === selected && usedFor !== "voice typing and files" && (
                    <Button
                      size="sm"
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
                  )}
                  {m.installed && m.id !== selected && (
                    <Button size="sm" aria-label={`Select ${m.name}`} onClick={() => update((s) => void (s.ai.localModel = m.id))}>
                      Select
                    </Button>
                  )}
                  {m.installed && (
                    <Button size="sm" variant="danger" icon={<Trash2 size={14} />} busy={removing === m.id} aria-label={`Remove ${m.name}`} onClick={() => remove(m)}>
                      Remove
                    </Button>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {!q && local.models.length > 3 && (
        <div className="row">
          <Button size="sm" aria-expanded={showAll} onClick={() => setShowAll(!showAll)}>
            {showAll ? "Show fewer languages" : `Show all ${local.models.length} languages`}
          </Button>
        </div>
      )}
      {confirm && (
        <Modal
          title={`Download ${confirm.name}?`}
          onClose={() => setConfirm(null)}
          footer={
            <>
              <Button onClick={() => setConfirm(null)}>Not now</Button>
              <Button
                variant="primary"
                icon={<Download size={15} />}
                onClick={() => {
                  install(confirm.id);
                  setConfirm(null);
                }}
              >
                Download {formatBytes(total(confirm))}
              </Button>
            </>
          }
        >
          <p>
            {local.engineInstalled
              ? `The model is ${formatBytes(confirm.downloadBytes)}.`
              : `The model is ${formatBytes(confirm.downloadBytes)} and the speech engine, needed once, is ${formatBytes(local.engineDownloadBytes)}.`}{" "}
            The model takes about {formatBytes(confirm.diskBytes)} on disk.
          </p>
          <p>Files come from the Vosk project's official addresses and are checked before use. Nothing you say or record is uploaded.</p>
          <p className="hint wrap-any">Saved in {local.folder}</p>
        </Modal>
      )}
    </Card>
  );
}
