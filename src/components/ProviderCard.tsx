import { useState } from "react";
import { HERE, isAndroid } from "../lib/platform";
import { ask } from "../lib/ask";
import { Bot, CircleUserRound, CircleAlert, CircleDashed, Cloud, CloudCog, HardDrive, Route, Smile, Sparkles, Waves, Zap, type LucideIcon } from "lucide-react";
import { CheckCircle as CircleCheck, ExternalLink } from "./Icon";
import { api, errorMessage, type AppSettings, type ModelUse, type ProviderId, type ProviderLink, type RegistryProvider } from "../lib/tauri";
import { buildModels, CAPABILITY_LABELS, isConnected, MODEL_PRICING_LABELS, PRICING_LABELS, supports } from "../lib/catalogue";
import { apiKeySchema } from "../lib/validation";
import { formatDate, formatDay } from "../lib/formatting";
import { liveLevels, modelFor, providerState } from "../lib/providerState";
import { useStore } from "../store";
import { Badge, Button, Card, Field, Select } from "./ui";

const ICONS: Record<string, LucideIcon> = { local: HardDrive, gemini: Sparkles, openai: Waves, groq: Zap, qwen: Cloud, openrouter: Route, huggingface: Smile, cloudflare: CloudCog, anthropic: Bot, chatgpt: CircleUserRound };

const ACCOUNT_ID = /^[0-9a-f]{32}$/i;

const LINKS: Array<{ link: ProviderLink; label: string; url: (p: RegistryProvider) => string | null }> = [
  { link: "key", label: "Get a key", url: (p) => p.keyUrl },
  { link: "pricing", label: "Pricing and limits", url: (p) => p.pricingUrl },
  { link: "terms", label: "Terms", url: (p) => p.termsUrl },
  { link: "privacy", label: "Privacy", url: (p) => p.privacyUrl },
];

export function ProviderLinkButton({ p, link, label }: { p: RegistryProvider; link: ProviderLink; label: string }) {
  const toast = useStore((s) => s.toast);
  return (
    <Button
      size="sm"
      variant="ghost"
      icon={<ExternalLink size={14} />}
      aria-label={`${label}: ${p.name} (opens your browser)`}
      onClick={() => api.openProviderLink(p.id, link).catch((e) => toast("error", errorMessage(e)))}
    >
      {label}
    </Button>
  );
}

/** Where content goes and what it costs, with the date the facts were read. */
export function Disclosure({ p }: { p: RegistryProvider }) {
  return (
    <div className="disclosure">
      <p>
        <strong>{PRICING_LABELS[p.pricing]}.</strong> {p.pricingNote}
      </p>
      {p.dataNote && <p>{p.dataNote}</p>}
      <p className="hint">
        Checked on the official pages on {formatDay(p.checked)}.{p.auth !== "none" && " Provider limits may change."}
      </p>
    </div>
  );
}

/** The five things that can be known about a live provider, each with its own time. */
export function LiveLevels({ p }: { p: RegistryProvider }) {
  const ai = useStore((s) => s.settings)!.ai;
  const status = useStore((s) => s.providers.find((x) => x.provider === p.id));
  const model = modelFor(ai, p.id, "live");
  const live = status?.live?.model === model ? status.live : null;
  return (
    <div className="stack">
      <ul className="levels" aria-label={`What has been verified for ${p.name} voice typing`}>
        {liveLevels(status, model, p.discovery).map((l) => (
          <li key={l.label} className={l.done ? "done" : ""}>
            {l.done ? <CircleCheck size={15} aria-hidden /> : <CircleDashed size={15} aria-hidden />}
            <span>
              {l.label}
              <span className="sr-only">{l.done ? ": yes." : ": no."}</span>
            </span>
            <span className="hint">
              {l.detail}
              {l.at && ` · ${formatDate(l.at)}`}
            </span>
          </li>
        ))}
      </ul>
      {live?.errorAt && (
        <p className="test-line bad">
          <CircleAlert size={15} aria-hidden /> Last live session failed {formatDate(live.errorAt)}: {live.error}
        </p>
      )}
    </div>
  );
}

/** Opens an authenticated session, waits for the provider's confirmation and closes it. No audio is sent. */
export function LiveTestButton({ provider, size = "md" }: { provider: string; size?: "sm" | "md" }) {
  const refresh = useStore((s) => s.refreshProviders);
  const toast = useStore((s) => s.toast);
  const [busy, setBusy] = useState(false);
  return (
    <Button
      size={size}
      busy={busy}
      title="Opens a session, waits for the provider to confirm it and closes it. Sends no audio."
      onClick={async () => {
        setBusy(true);
        try {
          await api.testLiveSession(provider);
          toast("success", "The provider confirmed a live session. No audio was sent, so speech itself is not tested yet.");
        } catch (e) {
          toast("error", errorMessage(e));
        } finally {
          await refresh();
          setBusy(false);
        }
      }}
    >
      Test live session
    </Button>
  );
}

export function CopyDiagnosticsButton() {
  const toast = useStore((s) => s.toast);
  return (
    <Button
      size="sm"
      variant="ghost"
      title="Copies facts about the last live session. No keys, audio, transcript text or file paths."
      onClick={async () => {
        try {
          const report = await api.liveDiagnosticsReport();
          if (!report) return toast("info", "There is no live session to report since the app started.");
          await api.copyText(report);
          toast("success", "Diagnostics copied. They contain no keys, audio or transcript text.");
        } catch (e) {
          toast("error", errorMessage(e));
        }
      }}
    >
      Copy diagnostics
    </Button>
  );
}

/** Sign-in with a ChatGPT account instead of a key. */
function Account({ p }: { p: RegistryProvider }) {
  const refresh = useStore((s) => s.refreshProviders);
  const toast = useStore((s) => s.toast);
  const status = useStore((s) => s.providers.find((x) => x.provider === p.id));
  const [busy, setBusy] = useState<"in" | "out" | "test" | null>(null);
  const last = status?.lastTest ?? null;
  const run = async (what: "in" | "out" | "test", job: () => Promise<unknown>) => {
    setBusy(what);
    try {
      await job();
      return true;
    } catch (e) {
      toast("error", errorMessage(e));
      return false;
    } finally {
      await refresh();
      setBusy(null);
    }
  };
  const signIn = async () => {
    if (!(await run("in", api.chatgptSignIn))) return;
    const ok = await ask("Your ChatGPT plan can now correct and translate text. Choose it for AI enhancement under Models in use, and for voice typing and files under \"Correct and translate with\" on those pages. It counts towards the limits of your plan, which you can see in the ChatGPT settings.", {
      title: "You're using your ChatGPT plan",
      okLabel: "Got it",
      cancelLabel: "Manage usage",
    });
    if (!ok) api.openProviderLink(p.id, "pricing").catch((e) => toast("error", errorMessage(e)));
  };
  return (
    <div className="stack">
      <p className="hint">{p.setup}</p>
      <div className="row">
        {busy === "in" ? (
          <>
            <Button variant="primary" busy>
              Waiting for your browser
            </Button>
            <Button onClick={() => api.cancelChatgptSignIn().catch(() => {})}>Cancel</Button>
          </>
        ) : status?.hasKey ? (
          <>
            <Button busy={busy === "test"} disabled={busy !== null} onClick={() => run("test", () => api.testProvider("chatgpt"))}>
              Test connection
            </Button>
            <Button
              variant="danger"
              busy={busy === "out"}
              disabled={busy !== null}
              onClick={async () => {
                if (await ask("Sign out of ChatGPT in this app? You can sign in again at any time.", { title: "Sign out", kind: "warning", okLabel: "Sign out", cancelLabel: "Stay signed in" })) run("out", () => api.removeApiKey("chatgpt"));
              }}
            >
              Sign out
            </Button>
          </>
        ) : (
          <Button variant="primary" icon={<ExternalLink size={15} />} disabled={busy !== null} onClick={signIn}>
            Continue with ChatGPT
          </Button>
        )}
      </div>
      {status?.hasKey && last && (
        <div className={`test-line ${last.ok ? "ok" : "bad"}`} role="status">
          {last.ok ? <CircleCheck size={15} aria-hidden /> : <CircleAlert size={15} aria-hidden />}
          {last.ok ? ` Using ChatGPT plan. Tested ${formatDate(last.at)}, ${last.models.length} models listed` : ` Last test failed ${formatDate(last.at)}: ${last.message ?? "unknown error"}`}
        </div>
      )}
      <p className="hint">Test connection: {p.testNote}</p>
    </div>
  );
}

function Setup({ p }: { p: RegistryProvider }) {
  const id = p.id as ProviderId;
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const refresh = useStore((s) => s.refreshProviders);
  const toast = useStore((s) => s.toast);
  const status = useStore((s) => s.providers.find((x) => x.provider === id));
  const [key, setKey] = useState("");
  const [account, setAccount] = useState(settings.ai.cloudflareAccount);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"save" | "test" | "remove" | null>(null);
  const present = !!status?.hasKey;
  const last = status?.lastTest ?? null;
  const region = p.regions.find((r) => r.id === settings.ai.qwenRegion);

  const test = async () => {
    setBusy("test");
    try {
      await api.testProvider(id);
    } catch {
      // The failure is recorded by the backend and shown below.
    } finally {
      await refresh();
      setBusy(null);
    }
  };
  const save = async () => {
    const r = apiKeySchema.safeParse(key);
    if (!r.success) return setError(r.error.issues[0].message);
    setBusy("save");
    setError(null);
    try {
      await api.saveApiKey(id, r.data);
      setKey("");
      await refresh();
      await test();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(null);
    }
  };

  return (
    <div className="stack">
      <p className="hint">{p.setup}</p>
      {p.regions.length > 0 && (
        <Field label="Region of your key" hint={region?.note || "Test the connection again after changing the region."}>
          <Select
            ariaLabel={`${p.name} region`}
            value={settings.ai.qwenRegion}
            onChange={(v) => update((s) => void (s.ai.qwenRegion = v as AppSettings["ai"]["qwenRegion"]))}
            options={p.regions.map((r) => ({ value: r.id, label: r.name }))}
          />
        </Field>
      )}
      {id === "cloudflare" && (
        <Field label="Account ID" hint="32 letters and digits. It is not a secret: without the token it opens nothing." error={account && !ACCOUNT_ID.test(account.trim()) ? "That is not an account ID. It has exactly 32 characters: digits and the letters a to f." : null}>
          <input
            className="input"
            spellCheck={false}
            autoComplete="off"
            placeholder="Paste your account ID"
            aria-label="Cloudflare account ID"
            value={account}
            onChange={(e) => {
              const v = e.target.value;
              setAccount(v);
              if (!v.trim() || ACCOUNT_ID.test(v.trim())) update((s) => void (s.ai.cloudflareAccount = v.trim().toLowerCase()));
            }}
          />
        </Field>
      )}
      <Field label={present ? "Replace API key" : "API key"} hint={isAndroid ? "Stored encrypted on this phone by Android and never shown again." : "Stored in Windows Credential Manager and never shown again."} error={error}>
        <form
          className="row nowrap"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <input
            className="input"
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder={present ? "Saved. Paste a new key to replace it." : "Paste your API key"}
            aria-label={`${p.name} API key`}
            value={key}
            onChange={(e) => setKey(e.target.value)}
          />
          <Button type="submit" variant="primary" busy={busy === "save"} disabled={!key || busy !== null}>
            Save
          </Button>
        </form>
      </Field>
      {present && (
        <>
          <div className="row">
            <Button busy={busy === "test"} disabled={busy !== null} onClick={test}>
              Test connection
            </Button>
            {supports(p, "live") && <LiveTestButton provider={id} />}
            <Button
              variant="danger"
              busy={busy === "remove"}
              disabled={busy !== null}
              onClick={async () => {
                if (!(await ask(`Remove the ${p.name} API key from ${HERE}?`, { title: "Remove key", kind: "warning", okLabel: "Remove", cancelLabel: "Keep" }))) return;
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
          <div className={`test-line ${last ? (last.ok ? "ok" : "bad") : ""}`} role="status">
            {!last ? (
              <>
                <CircleDashed size={15} aria-hidden /> Connection not tested yet.
              </>
            ) : last.ok ? (
              <>
                <CircleCheck size={15} aria-hidden /> Connection tested {formatDate(last.at)}
                {p.discovery && ` · ${last.models.length} models listed`}
              </>
            ) : (
              <>
                <CircleAlert size={15} aria-hidden /> Last test failed {formatDate(last.at)}: {last.message ?? "unknown error"}
              </>
            )}
          </div>
          <p className="hint">Test connection: {p.testNote}</p>
          {supports(p, "live") && <LiveLevels p={p} />}
        </>
      )}
    </div>
  );
}

function ModelSummary({ p, onPick }: { p: RegistryProvider; onPick: (use: ModelUse) => void }) {
  const test = useStore((s) => s.providers.find((x) => x.provider === p.id)?.lastTest);
  return (
    <div className="stack">
      {(["live", "file", "text"] as const)
        .filter((u) => supports(p, u))
        .map((u) => {
          const { rows } = buildModels(p, test, u);
          const label = CAPABILITY_LABELS[u === "live" ? "liveTranscription" : u === "file" ? "fileTranscription" : "textEnhancement"];
          return (
            <div key={u} className="row">
              <div className="list-main">
                <strong>{label}</strong>
                <span className="hint">
                  {rows.length
                    ? rows
                        .slice(0, 3)
                        .map((m) => `${m.name} (${MODEL_PRICING_LABELS[m.pricing].toLowerCase()})`)
                        .join(", ") + (rows.length > 3 ? ` and ${rows.length - 3} more` : "")
                    : "Test the connection to list models."}
                </span>
              </div>
              <Button size="sm" aria-label={`Choose a ${p.name} model for ${label.toLowerCase()}`} onClick={() => onPick(u)}>
                Choose
              </Button>
            </div>
          );
        })}
    </div>
  );
}

export function ProviderCard({ p, onPickModel }: { p: RegistryProvider; onPickModel: (use: ModelUse) => void }) {
  const providers = useStore((s) => s.providers);
  const local = useStore((s) => s.local);
  const [open, setOpen] = useState<"setup" | "models" | null>(null);
  const Icon = ICONS[p.id] ?? Cloud;
  const isLocal = p.auth === "none";
  const connected = isConnected(p, providers, local);
  const state = isLocal
    ? { label: connected ? "Model downloaded" : "No model downloaded", tone: connected ? ("good" as const) : ("outline" as const) }
    : connected
      ? providerState(providers, p.id)
      : { label: "Not connected", tone: "outline" as const };
  const toggle = (what: "setup" | "models") => setOpen(open === what ? null : what);

  return (
    <Card
      className="provider-card"
      title={
        <>
          <Icon size={17} aria-hidden /> {p.name}
        </>
      }
      actions={p.integration === "available" ? <Badge tone={state.tone}>{state.label}</Badge> : <Badge tone="outline">Not available in this app</Badge>}
    >
      <p className="muted">{p.summary}</p>
      <div className="caps">
        {p.capabilities.map((c) => (
          <Badge key={c} tone={c === "localOfflineTranscription" ? "good" : "accent"}>
            {CAPABILITY_LABELS[c]}
          </Badge>
        ))}
        <Badge tone="outline">{isLocal ? "No API key" : p.auth === "account" ? "Sign in, no API key" : "API key"}</Badge>
        <Badge tone="outline">{PRICING_LABELS[p.pricing]}</Badge>
      </div>
      <div className="row card-foot">
        {p.integration === "available" &&
          (isLocal ? (
            <Button size="sm" onClick={() => document.getElementById("local-models")?.scrollIntoView({ block: "start" })}>
              Manage models
            </Button>
          ) : (
            <>
              <Button size="sm" variant={connected ? "secondary" : "primary"} aria-expanded={open === "setup"} aria-label={`${connected ? "Configure and test" : "Connect"} ${p.name}`} onClick={() => toggle("setup")}>
                {connected ? "Configure and test" : "Connect"}
              </Button>
              <Button size="sm" aria-expanded={open === "models"} aria-label={`${p.name} models`} onClick={() => toggle("models")}>
                Models
              </Button>
            </>
          ))}
        <ProviderLinkButton p={p} link="docs" label="Documentation" />
      </div>
      {open && (
        <>
          <div className="divider" />
          {open === "setup" ? p.auth === "account" ? <Account p={p} /> : <Setup p={p} /> : <ModelSummary p={p} onPick={onPickModel} />}
          <Disclosure p={p} />
          <div className="row">
            {LINKS.filter((l) => l.url(p)).map((l) => (
              <ProviderLinkButton key={l.link} p={p} link={l.link} label={p.auth === "account" && l.link === "pricing" ? "Manage usage" : l.label} />
            ))}
          </div>
        </>
      )}
    </Card>
  );
}
