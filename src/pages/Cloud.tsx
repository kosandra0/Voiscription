import { useCallback, useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";
import { cloud, CONFIRM_MAIL_NOTICE, PASSWORD_MAIL_NOTICE, PROVIDERS, providerLabel, restoredNotice, unconnected, type AccountSummary, type CloudStatus, type ConnectResult, type Enrolment, type SignInProvider } from "../lib/cloud";
import { api, errorMessage, EVENTS, on } from "../lib/tauri";
import { ask } from "../lib/ask";
import { formatDate } from "../lib/formatting";
import { useStore } from "../store";
import { ProfileCard } from "../components/ProfileCard";
import { ProviderMark } from "../components/BrandIcons";
import { Badge, Button, Card, Field, Modal, PageHeader, Toggle } from "../components/ui";
import { HERE } from "../lib/platform";

type Toast = ReturnType<typeof useStore.getState>["toast"];

/** Runs one action at a time and shows what went wrong. */
function useBusy() {
  const [busy, setBusy] = useState("");
  const toast: Toast = useStore((s) => s.toast);
  const run = useCallback(
    async (name: string, action: () => Promise<void>) => {
      setBusy(name);
      try {
        await action();
      } catch (e) {
        const message = errorMessage(e);
        // Cancelling is not a failure.
        if (message !== "Operation cancelled") toast("error", message);
      } finally {
        setBusy("");
      }
    },
    [toast],
  );
  return { busy, run, toast };
}

function CodeInput({ value, onChange, onEnter }: { value: string; onChange: (v: string) => void; onEnter: () => void }) {
  return (
    <input
      className="input code-input"
      inputMode="numeric"
      autoComplete="one-time-code"
      aria-label="6-digit code"
      placeholder="123456"
      maxLength={7}
      value={value}
      onChange={(e) => onChange(e.target.value.replace(/[^\d ]/g, ""))}
      onKeyDown={(e) => e.key === "Enter" && onEnter()}
    />
  );
}

/** Email and password fields with the given buttons. */
function EmailForm({ busy, actions }: { busy: boolean; actions: (email: string, password: string) => React.ReactNode }) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  return (
    <form className="stack" onSubmit={(e) => e.preventDefault()}>
      <div className="grid-2">
        <Field label="Email">
          <input className="input" type="email" autoComplete="email" value={email} disabled={busy} onChange={(e) => setEmail(e.target.value)} />
        </Field>
        <Field label="Password">
          <input className="input" type="password" autoComplete="current-password" value={password} disabled={busy} onChange={(e) => setPassword(e.target.value)} />
        </Field>
      </div>
      <div className="row">{actions(email, password)}</div>
    </form>
  );
}

function Waiting({ onCancel }: { onCancel: () => void }) {
  return (
    <div className="row" role="status">
      <span className="spinner" aria-hidden />
      <span>Finish in your browser. This page updates by itself.</span>
      <Button size="sm" onClick={onCancel}>
        Cancel
      </Button>
    </div>
  );
}

function WhatIsStored() {
  const logDir = useStore((s) => s.appInfo?.logDir);
  return (
    <Card title="What your account stores">
      <p>
        Transcripts and their translations, statistics, the list of recordings (names and lengths) and settings such as the theme, languages, your display name and your profile picture, and what Voiscription has learned from you: corrections, names and the languages you speak. Nothing is sent until you turn sync on.
      </p>
      <p className="muted">Never stored: your API keys, audio, file locations and logs.</p>
      <p className="hint wrap-any">
        If a sign-in does not work, the reason is written to <span className="mono">sign-in.log</span>
        {logDir ? <> in <span className="mono">{logDir}</span></> : null}. It never holds passwords, codes or email addresses.
      </p>
      <div className="row">
        <Button size="sm" onClick={() => api.openAboutLink("privacy")}>
          Privacy policy
        </Button>
      </div>
    </Card>
  );
}

/** After a sign-in: an account that already holds data brings it, and its settings, to this PC. */
async function restoreAfterSignIn(toast: Toast) {
  try {
    const note = restoredNotice(await cloud.restore());
    if (note) toast("info", note);
  } catch (e) {
    toast("error", `You are signed in, but the data of your account could not be brought back: ${errorMessage(e)}`);
  }
}

function SignedOut() {
  const { busy, run, toast } = useBusy();
  const provider = PROVIDERS.find((p) => p.id === busy);
  return (
    <>
      <Card title="Sign in" description="Optional. The app works fully without an account.">
        <div className="stack">
          <div className="row">
            {PROVIDERS.map((p) => (
              <Button key={p.id} busy={busy === p.id} disabled={!!busy} onClick={() => run(p.id, async () => { await cloud.providerSignIn(p.id); await restoreAfterSignIn(toast); })}>
                <ProviderMark id={p.id} />
                Continue with {p.label}
              </Button>
            ))}
          </div>
          {provider && <Waiting onCancel={() => cloud.cancel()} />}
          <p className="muted">Or with your email:</p>
          <EmailForm
            busy={!!busy}
            actions={(email, password) => (
              <>
                <Button variant="primary" type="submit" busy={busy === "in"} disabled={!!busy || !email || !password} onClick={() => run("in", async () => { await cloud.signIn(email, password); await restoreAfterSignIn(toast); })}>
                  Sign in
                </Button>
                <Button
                  busy={busy === "up"}
                  disabled={!!busy || !email || password.length < 8}
                  onClick={() =>
                    run("up", async () => {
                      if (await cloud.signUp(email, password)) toast("info", CONFIRM_MAIL_NOTICE);
                      else await restoreAfterSignIn(toast);
                    })
                  }
                >
                  Create account
                </Button>
                <span className="spacer" />
                <Button
                  variant="ghost"
                  busy={busy === "forgot"}
                  disabled={!!busy || !email}
                  onClick={() =>
                    run("forgot", async () => {
                      await cloud.forgotPassword(email);
                      toast("info", PASSWORD_MAIL_NOTICE);
                    })
                  }
                >
                  Forgot password?
                </Button>
              </>
            )}
          />
          <p className="hint">A new password needs at least 8 characters.</p>
        </div>
      </Card>
      <WhatIsStored />
    </>
  );
}

function CodeStep() {
  const { busy, run, toast } = useBusy();
  const [code, setCode] = useState("");
  const submit = () => run("code", async () => { await cloud.enterCode(code); await restoreAfterSignIn(toast); });
  return (
    <Card title="Two-step login" description="Enter the 6 digits shown in your authenticator app.">
      <div className="row">
        <CodeInput value={code} onChange={setCode} onEnter={submit} />
        <Button variant="primary" busy={busy === "code"} disabled={code.replace(/ /g, "").length !== 6} onClick={submit}>
          Confirm
        </Button>
        <span className="spacer" />
        <Button variant="ghost" busy={busy === "out"} onClick={() => run("out", () => cloud.signOut())}>
          Sign out
        </Button>
      </div>
    </Card>
  );
}

function NewPassword() {
  const { busy, run, toast } = useBusy();
  const [password, setPassword] = useState("");
  return (
    <Card title="Choose a new password">
      <div className="row nowrap">
        <input className="input" type="password" autoComplete="new-password" aria-label="New password" placeholder="At least 8 characters" value={password} onChange={(e) => setPassword(e.target.value)} />
        <Button
          variant="primary"
          busy={busy === "save"}
          disabled={password.length < 8}
          onClick={() =>
            run("save", async () => {
              await cloud.setPassword(password);
              toast("success", "Your new password is saved.");
            })
          }
        >
          Save password
        </Button>
      </div>
    </Card>
  );
}

function SyncCard({ status, reload }: { status: CloudStatus; reload: () => void }) {
  const { busy, run } = useBusy();
  const [choosing, setChoosing] = useState(false);
  const { sync } = status;
  const enable = (choice: "combine" | "replace" | null) =>
    run("sync", async () => {
      setChoosing(false);
      if (!(await cloud.enableSync(choice))) setChoosing(true);
      reload();
    });
  return (
    <Card title="Sync">
      <Toggle
        label="Sync with my account"
        hint="Keeps your transcripts, statistics and settings the same on every PC where you sign in."
        checked={sync.enabled}
        disabled={!!busy}
        onChange={(v) => (v ? enable(null) : run("sync", () => cloud.disableSync()))}
      />
      {sync.enabled && (
        <div className="row">
          <Button size="sm" icon={<RefreshCw size={14} />} busy={sync.running || busy === "now"} onClick={() => run("now", () => cloud.syncNow())}>
            Sync now
          </Button>
          <span className="muted">{sync.running ? "Syncing…" : sync.lastSync ? `Last synced ${formatDate(sync.lastSync)}` : "Not synced yet"}</span>
        </div>
      )}
      {sync.error && (
        <p className="field-error" role="alert">
          {sync.error}
        </p>
      )}
      {choosing && (
        <Modal
          title="This PC has another account's data"
          onClose={() => setChoosing(false)}
          footer={
            <>
              <Button onClick={() => setChoosing(false)}>Cancel</Button>
              <Button variant="danger" onClick={() => enable("replace")}>
                Replace it
              </Button>
              <Button variant="primary" onClick={() => enable("combine")}>
                Add it to this account
              </Button>
            </>
          }
        >
          <p>The transcripts on {HERE} were synced with a different account.</p>
          <p>
            <strong>Add it to this account</strong> keeps them and uploads them here too. <strong>Replace it</strong> removes them from {HERE} and shows this account's data instead. A safety copy is saved first.
          </p>
        </Modal>
      )}
    </Card>
  );
}

/** Sets or changes the password of the signed-in account, so that its email address also signs in. */
function PasswordCard({ email }: { email: string }) {
  const { busy, run, toast } = useBusy();
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const different = again !== "" && again !== password;
  const ready = password.length >= 8 && password === again;
  const save = () =>
    run("password", async () => {
      await cloud.setPassword(password);
      setPassword("");
      setAgain("");
      toast("success", `Password saved. You can now also sign in with ${email} and this password.`);
    });
  return (
    <Card title="Password" description={`Lets you also sign in with ${email} and a password, without Google, GitHub, Discord or Spotify.`}>
      <form
        className="stack"
        onSubmit={(e) => {
          e.preventDefault();
          if (ready && !busy) save();
        }}
      >
        <div className="grid-2">
          <Field label="New password" hint="At least 8 characters. This sets a password, or changes the one you have.">
            <input className="input" type="password" autoComplete="new-password" value={password} disabled={!!busy} onChange={(e) => setPassword(e.target.value)} />
          </Field>
          <Field label="Repeat it" error={different ? "The two passwords are different." : null}>
            <input className="input" type="password" autoComplete="new-password" value={again} disabled={!!busy} onChange={(e) => setAgain(e.target.value)} />
          </Field>
        </div>
        <div className="row">
          <Button variant="primary" type="submit" busy={busy === "password"} disabled={!ready || !!busy}>
            Save password
          </Button>
        </div>
      </form>
    </Card>
  );
}

function Counts({ title, s }: { title: string; s: AccountSummary }) {
  return (
    <div className="stack account-counts">
      <h3>{title}</h3>
      <p>
        {s.transcripts} transcripts
        <br />
        {s.recordings} recordings listed
        <br />
        {s.words.toLocaleString()} words in statistics
        <br />
        <span className="muted">{s.newest ? `Newest: ${formatDate(s.newest)}` : "No transcripts"}</span>
      </p>
    </div>
  );
}

/** Which account's data stays, or the other account's two-step code. */
function ConnectDialog({ step, email, onStep }: { step: ConnectResult; email: string; onStep: (r: ConnectResult | null) => void }) {
  const { busy, run, toast } = useBusy();
  const [code, setCode] = useState("");
  const cancel = () => {
    cloud.connectCancel().catch(() => {});
    onStep(null);
  };
  if (step.step === "code") {
    const submit = () => run("code", async () => onStep(await cloud.connectCode(code)));
    return (
      <Modal
        title="The other account uses two-step login"
        onClose={cancel}
        footer={
          <>
            <Button onClick={cancel}>Cancel</Button>
            <Button variant="primary" busy={busy === "code"} onClick={submit}>
              Confirm
            </Button>
          </>
        }
      >
        <p>Enter the 6 digits for that account from your authenticator app.</p>
        <CodeInput value={code} onChange={setCode} onEnter={submit} />
      </Modal>
    );
  }
  if (step.step !== "choose") return null;
  const keep = (which: "mine" | "theirs") =>
    run(which, async () => {
      const copy = await cloud.connectChoose(which);
      onStep(null);
      toast("success", `Accounts connected. A copy of the removed data is in ${copy}`);
    });
  return (
    <Modal
      title="Both accounts have data. Which do you want to keep?"
      onClose={busy ? () => {} : cancel}
      footer={
        <>
          <Button disabled={!!busy} onClick={cancel}>
            Cancel
          </Button>
          <Button busy={busy === "theirs"} disabled={!!busy} onClick={() => keep("theirs")}>
            Keep the other account's
          </Button>
          <Button variant="primary" busy={busy === "mine"} disabled={!!busy} onClick={() => keep("mine")}>
            Keep this account's
          </Button>
        </>
      }
    >
      <div className="grid-2">
        <Counts title={email || "This account"} s={step.mine} />
        <Counts title={step.theirEmail || "The other account"} s={step.theirs} />
      </div>
      <p>The data you do not keep is removed from the cloud for good. A copy of it is saved on {HERE} first.</p>
      <p className="muted">Both sign-ins then open the data you kept. An email and password of the other account stop working.</p>
    </Modal>
  );
}

function SignIns({ status, reload }: { status: CloudStatus; reload: () => void }) {
  const { busy, run, toast } = useBusy();
  const [step, setStep] = useState<ConnectResult | null>(null);
  const [withEmail, setWithEmail] = useState(false);
  // An email account cannot move into this one: it is removed, and only its data stays.
  const viaEmail = useRef(false);
  const onStep = (r: ConnectResult | null) => {
    if (r?.step === "already") toast("info", "That sign-in already belongs to this account.");
    if (r?.step === "connected") {
      toast(
        "success",
        viaEmail.current
          ? "Connected. The data of that account is now in this account. Its email and password no longer exist: to sign in with an email here, save a password below."
          : "Connected. That sign-in now opens this account.",
      );
    }
    setStep(r && (r.step === "choose" || r.step === "code") ? r : null);
    reload();
  };
  const connect = (provider: SignInProvider) =>
    run(provider, async () => {
      viaEmail.current = false;
      onStep(await cloud.connectProvider(provider));
    });
  const waiting = PROVIDERS.some((p) => p.id === busy);
  // A service that already opens this account is not offered again.
  const open = unconnected(status.identities);
  return (
    <Card title="Sign-in methods" description="Each of these opens this account and the same data.">
      <ul className="list sign-ins">
        {status.identities.map((i) => (
          <li key={i.id} className="list-item">
            <div className="list-main">
              <span className="list-title provider-title">
                <ProviderMark id={i.provider} />
                {providerLabel(i.provider)}
              </span>
              <span className="list-sub">{i.email}</span>
            </div>
            {i.provider !== "email" && status.identities.length > 1 && (
              <Button
                size="sm"
                busy={busy === i.id}
                disabled={!!busy}
                onClick={async () => {
                  if (!(await ask(`${providerLabel(i.provider)} will no longer open this account.`, { title: "Disconnect this sign-in?", kind: "warning", okLabel: "Disconnect" }))) return;
                  run(i.id, async () => {
                    await cloud.disconnect(i.id);
                    reload();
                  });
                }}
              >
                Disconnect
              </Button>
            )}
          </li>
        ))}
      </ul>
      <p className="muted">
        {!status.sync.enabled
          ? "Turn on sync to connect another account."
          : open.length
            ? "Connect another account. If it has data of its own, you choose which data to keep."
            : "Google, GitHub, Discord and Spotify are all connected. You can still add an email account."}
      </p>
      <div className="row">
        {open.map((p) => (
          <Button key={p.id} size="sm" busy={busy === p.id} disabled={!!busy || !status.sync.enabled} onClick={() => connect(p.id)}>
            <ProviderMark id={p.id} size={16} />
            {p.label}
          </Button>
        ))}
        <Button size="sm" disabled={!!busy || !status.sync.enabled} aria-expanded={withEmail} onClick={() => setWithEmail(!withEmail)}>
          <ProviderMark id="email" size={16} />
          Email account
        </Button>
      </div>
      {waiting && <Waiting onCancel={() => cloud.cancel()} />}
      {status.connecting && !step && !busy && (
        <div className="row">
          <span className="muted">Connecting another account was not finished.</span>
          <Button size="sm" onClick={() => run("stop", async () => cloud.connectCancel().then(reload))}>
            Cancel it
          </Button>
        </div>
      )}
      {withEmail && status.sync.enabled && (
        <p className="hint">
          For a second account that signs in with an email and a password. Its data joins this account, and that email and password stop working afterwards. To sign in here with an email, save a password below instead.
        </p>
      )}
      {withEmail && status.sync.enabled && (
        <EmailForm
          busy={!!busy}
          actions={(email, password) => (
            <Button type="submit" busy={busy === "email"} disabled={!!busy || !email || !password} onClick={() =>
                run("email", async () => {
                  viaEmail.current = true;
                  onStep(await cloud.connectEmail(email, password));
                })
              }>
              Connect this account
            </Button>
          )}
        />
      )}
      {step && <ConnectDialog step={step} email={status.email} onStep={onStep} />}
    </Card>
  );
}

function TwoStep({ on: isOn, reload }: { on: boolean; reload: () => void }) {
  const { busy, run, toast } = useBusy();
  const [setup, setSetup] = useState<Enrolment | null>(null);
  const [turningOff, setTurningOff] = useState(false);
  const [code, setCode] = useState("");
  const done = (message: string) => {
    setSetup(null);
    setTurningOff(false);
    setCode("");
    toast("success", message);
    reload();
  };
  const confirm = () =>
    run("confirm", async () => {
      await cloud.confirmTwoStep(setup!.factorId, code);
      done("Two-step login is on.");
    });
  const off = () =>
    run("off", async () => {
      await cloud.stopTwoStep(code);
      done("Two-step login is off.");
    });
  return (
    <Card
      title="Two-step login"
      description="Asks for a code from Google Authenticator, or a similar app, when you sign in."
      actions={<Badge tone={isOn ? "good" : "neutral"}>{isOn ? "On" : "Off"}</Badge>}
    >
      {!isOn && !setup && (
        <div className="row">
          <Button busy={busy === "start"} onClick={() => run("start", async () => setSetup(await cloud.startTwoStep()))}>
            Turn on
          </Button>
        </div>
      )}
      {setup && (
        <div className="stack">
          <p>Scan this with your authenticator app, then enter the 6 digits it shows.</p>
          <img className="qr" src={setup.qr} alt="Code for the authenticator app" width={200} height={200} />
          <p className="hint wrap-any">
            Cannot scan? Type this key into the app: <span className="mono">{setup.secret}</span>
          </p>
          <p className="hint">Keep the phone safe: without the app you cannot sign in to this account.</p>
          <div className="row">
            <CodeInput value={code} onChange={setCode} onEnter={confirm} />
            <Button variant="primary" busy={busy === "confirm"} disabled={code.replace(/ /g, "").length !== 6} onClick={confirm}>
              Confirm
            </Button>
            <Button
              onClick={() => {
                setSetup(null);
                setCode("");
              }}
            >
              Cancel
            </Button>
          </div>
        </div>
      )}
      {isOn && !turningOff && (
        <div className="row">
          <Button onClick={() => setTurningOff(true)}>Turn off</Button>
        </div>
      )}
      {isOn && turningOff && (
        <div className="row">
          <CodeInput value={code} onChange={setCode} onEnter={off} />
          <Button variant="danger" busy={busy === "off"} disabled={code.replace(/ /g, "").length !== 6} onClick={off}>
            Turn off
          </Button>
          <Button onClick={() => setTurningOff(false)}>Cancel</Button>
        </div>
      )}
    </Card>
  );
}

function YourData({ reload }: { reload: () => void }) {
  const { busy, run, toast } = useBusy();
  return (
    <Card title="Your data">
      <div className="row">
        <Button busy={busy === "download"} disabled={!!busy} onClick={() => run("download", async () => toast("success", `Saved to ${await cloud.download()}`))}>
          Download a copy
        </Button>
        <span className="spacer" />
        <Button
          busy={busy === "data"}
          disabled={!!busy}
          onClick={async () => {
            if (!(await ask(`Everything stored in your account is deleted and sync is turned off. What is on ${HERE} stays.`, { title: "Delete cloud data?", kind: "warning", okLabel: "Delete cloud data" }))) return;
            run("data", async () => {
              await cloud.deleteData();
              toast("success", "Your cloud data is deleted.");
              reload();
            });
          }}
        >
          Delete cloud data
        </Button>
        <Button
          variant="danger"
          busy={busy === "account"}
          disabled={!!busy}
          onClick={async () => {
            if (!(await ask(`Your account and everything stored in it are deleted for good. What is on ${HERE} stays.`, { title: "Delete your account?", kind: "warning", okLabel: "Delete account" }))) return;
            run("account", async () => {
              await cloud.deleteAccount();
              toast("success", "Your account is deleted.");
            });
          }}
        >
          Delete account
        </Button>
      </div>
    </Card>
  );
}

export default function CloudPage() {
  const [status, setStatus] = useState<CloudStatus | null>(null);
  const [error, setError] = useState("");
  const { busy, run } = useBusy();
  const reload = useCallback(() => {
    cloud
      .status()
      .then((s) => {
        setStatus(s);
        setError("");
      })
      .catch((e) => setError(errorMessage(e)));
  }, []);
  useEffect(() => {
    reload();
    const sub = on<null>(EVENTS.cloud, reload);
    return () => {
      sub.then((un) => un());
    };
  }, [reload]);

  let body = null;
  if (error) {
    body = (
      <Card title="The account could not be read">
        <p className="field-error">{error}</p>
        <div className="row">
          <Button onClick={reload}>Try again</Button>
        </div>
      </Card>
    );
  } else if (!status) {
    body = (
      <p className="row muted" aria-busy="true">
        <span className="spinner" aria-hidden /> Loading…
      </p>
    );
  } else if (!status.signedIn) {
    body = <SignedOut />;
  } else if (status.needsCode) {
    body = <CodeStep />;
  } else {
    body = (
      <>
        {status.recovery && <NewPassword />}
        <Card title="Account">
          <div className="row">
            <strong className="wrap-any">{status.email || "Signed in"}</strong>
            {status.offline && <Badge tone="warn">Offline</Badge>}
            <span className="spacer" />
            <Button busy={busy === "out"} onClick={() => run("out", () => cloud.signOut())}>
              Sign out
            </Button>
          </div>
        </Card>
        <SyncCard status={status} reload={reload} />
        {!status.offline && (
          <>
            <SignIns status={status} reload={reload} />
            {status.email && <PasswordCard email={status.email} />}
            <TwoStep on={status.twoStep} reload={reload} />
            <YourData reload={reload} />
          </>
        )}
        <WhatIsStored />
      </>
    );
  }
  return (
    <div className="page">
      <PageHeader title="Account Management" subtitle="Your profile, your sign-in methods, and your data on your other PCs." />
      <ProfileCard />
      {body}
    </div>
  );
}
