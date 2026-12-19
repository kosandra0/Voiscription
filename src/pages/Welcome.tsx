// The first pages: sign in (or go on without an email), choose a name, get started. They always use the plum theme.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { isAndroid } from "../lib/platform";
import { ArrowRight, Check, Mail, Pencil, User, ChevronLeft } from "lucide-react";
import { AnimatedLogo } from "../components/AnimatedLogo";
import { PhonePermissions } from "../components/PhonePermissions";
import { api, errorMessage } from "../lib/tauri";
import { cloud, CONFIRM_MAIL_NOTICE, PASSWORD_MAIL_NOTICE, restoredNotice, type CloudStatus, type SignInProvider } from "../lib/cloud";
import { useStore } from "../store";
import { DiscordMark, GitHubMark, GoogleMark, SpotifyMark } from "../components/BrandIcons";
import { applyAppearance } from "../lib/appearance";
import { pictureFromFile } from "../lib/avatar";

type Step = "signin" | "email" | "code" | "name" | "permissions" | "done";
const STEPS: Array<{ id: "signin" | "name" | "permissions" | "done"; label: string }> = [
  { id: "signin", label: "Sign in" },
  { id: "name", label: "Your name" },
  // A phone asks for more than a PC does.
  ...(isAndroid ? [{ id: "permissions" as const, label: "Permissions" }] : []),
  { id: "done", label: "Get started" },
];

function Stepper({ step }: { step: Step }) {
  const at = Math.max(0, STEPS.findIndex((s) => s.id === step));
  return (
    <ol className="stepper" aria-label="Progress">
      {STEPS.map((s, i) => (
        <li key={s.id} className={i < at ? "done" : i === at ? "now" : ""} aria-current={i === at ? "step" : undefined}>
          <span className="stepper-dot">{i < at && <Check size={10} strokeWidth={3} aria-hidden />}</span>
          <span>{s.label}</span>
        </li>
      ))}
    </ol>
  );
}

const SERVICES: Array<{ id: SignInProvider; label: string; mark: ReactNode }> = [
  { id: "google", label: "Continue with Google", mark: <GoogleMark /> },
  { id: "discord", label: "Continue with Discord", mark: <DiscordMark /> },
  { id: "spotify", label: "Continue with Spotify", mark: <SpotifyMark /> },
  { id: "github", label: "Continue with GitHub", mark: <GitHubMark /> },
];

export default function Welcome() {
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const [step, setStep] = useState<Step>("signin");
  const [busy, setBusy] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [name, setName] = useState(settings.general.profileName);
  const [problem, setProblem] = useState("");
  const [signedAs, setSignedAs] = useState("");

  // These pages look the same for everybody, whatever theme is saved.
  useEffect(() => {
    document.documentElement.dataset.theme = "plum";
    document.documentElement.dataset.tone = "dark";
    document.documentElement.dataset.accent = "theme";
    return () => applyAppearance(useStore.getState().settings!.appearance);
  }, []);

  // A name saved in the account arrives a moment after signing in (sync): show it in the box if nothing was typed yet.
  useEffect(() => {
    setName((typed) => typed || settings.general.profileName);
  }, [settings.general.profileName]);

  // Where to go once somebody is signed in: an account that has a name saved (it arrives with the account's settings)
  // is not asked for one again.
  const ready: Step = isAndroid ? "permissions" : "done";
  const afterSignIn = () => setStep(useStore.getState().settings?.general.profileName ? ready : "name");

  // Somebody who is signed in already goes straight on, unless the pages were asked for again (Settings).
  useEffect(() => {
    const again = sessionStorage.getItem("welcome-again") === "1";
    sessionStorage.removeItem("welcome-again");
    cloud
      .status()
      .then((s) => {
        if (!s.signedIn || s.needsCode) return;
        if (again) setSignedAs(s.email);
        else afterSignIn();
      })
      .catch(() => {});
  }, []);

  const after = async (s: CloudStatus) => {
    if (s.needsCode) {
      setStep("code");
      return;
    }
    if (!s.signedIn) return;
    // An account that already holds data brings it, with the name and picture, to this PC.
    setBusy("restore");
    try {
      const note = restoredNotice(await cloud.restore());
      if (note) toast("info", note);
    } catch (e) {
      toast("error", `You are signed in, but the data of your account could not be brought back: ${errorMessage(e)}`);
    }
    afterSignIn();
  };
  const attempt = async (what: string, run: () => Promise<unknown>) => {
    setBusy(what);
    setProblem("");
    try {
      await run();
      await after(await cloud.status());
    } catch (e) {
      const m = errorMessage(e);
      if (!/cancel/i.test(m)) setProblem(m);
    } finally {
      setBusy("");
    }
  };
  const finish = async () => {
    await update((s) => void (s.general.onboardingDone = true));
  };
  const pictureInput = useRef<HTMLInputElement>(null);
  const choosePicture = async (f: File | undefined) => {
    if (!f) return;
    try {
      const pic = await pictureFromFile(f);
      await update((s) => void (s.general.profilePicture = pic));
    } catch (e) {
      toast("error", errorMessage(e));
    }
  };
  const saveName = async (keep: boolean) => {
    if (keep && name.trim()) await update((s) => void (s.general.profileName = name.trim()));
    setStep(ready);
  };

  const busyProvider = SERVICES.find((s) => s.id === busy);
  return (
    <div className="welcome">
      <div className="welcome-card">
        <Stepper step={step} />
        {step === "signin" && (
          <div className="welcome-body" key="signin">
            <AnimatedLogo className="welcome-logo" size={96} />
            <h1>Welcome to Voiscription</h1>
            <p className="welcome-sub">Voice typing, recording and AI transcription — all in one place.</p>
            {signedAs && (
              <button type="button" className="provider-btn outline" onClick={afterSignIn}>
                <span className="provider-mark">
                  <Check size={22} aria-hidden />
                </span>
                <span>Continue as {signedAs}</span>
              </button>
            )}
            <div className="welcome-buttons">
              {SERVICES.map((s) => (
                <button key={s.id} type="button" className="provider-btn" disabled={!!busy} onClick={() => attempt(s.id, () => cloud.providerSignIn(s.id))}>
                  <span className="provider-mark">{busy === s.id ? <span className="spinner" aria-hidden /> : s.mark}</span>
                  <span>{s.label}</span>
                </button>
              ))}
            </div>
            {busy === "restore" && (
              <p className="welcome-wait" role="status">
                Signed in. Bringing your data back…
              </p>
            )}
            {busyProvider && (
              <p className="welcome-wait" role="status">
                Finish signing in with {busyProvider.label.replace("Continue with ", "")} in your browser.{" "}
                <button type="button" className="link-btn" onClick={() => void cloud.cancel()}>
                  Cancel
                </button>
              </p>
            )}
            <div className="or-line">
              <span>or</span>
            </div>
            <div className="welcome-buttons">
              <button type="button" className="provider-btn" disabled={!!busy} onClick={() => setStep("email")}>
                <span className="provider-mark">
                  <Mail size={22} aria-hidden />
                </span>
                <span>Continue with email</span>
              </button>
              <button type="button" className="provider-btn outline" disabled={!!busy} onClick={() => setStep("name")}>
                <span className="provider-mark">
                  <User size={22} aria-hidden />
                </span>
                <span>Continue without an email</span>
              </button>
            </div>
            {problem && (
              <p className="welcome-problem" role="alert">
                {problem}
              </p>
            )}
            <p className="welcome-terms">
              By continuing, you agree to our{" "}
              <button type="button" className="link-btn" onClick={() => void api.openAboutLink("privacy")}>
                Privacy Policy
              </button>
              . Signing in is optional; you can connect accounts later under Cloud.
            </p>
          </div>
        )}
        {step === "email" && (
          <form
            className="welcome-body"
            key="email"
            onSubmit={(e) => {
              e.preventDefault();
              void attempt("signin", () => cloud.signIn(email.trim(), password));
            }}
          >
            <button type="button" className="back-btn" onClick={() => setStep("signin")}>
              <ChevronLeft size={16} aria-hidden /> Back
            </button>
            <h1>Continue with email</h1>
            <p className="welcome-sub">Sign in, or create an account with your email and a password.</p>
            <label className="welcome-field">
              <Mail size={18} aria-hidden />
              <input type="email" autoComplete="email" placeholder="Email address" value={email} onChange={(e) => setEmail(e.target.value)} />
            </label>
            <label className="welcome-field">
              <User size={18} aria-hidden />
              <input type="password" autoComplete="current-password" placeholder="Password (at least 8 characters)" value={password} onChange={(e) => setPassword(e.target.value)} />
            </label>
            {problem && (
              <p className="welcome-problem" role="alert">
                {problem}
              </p>
            )}
            <button type="submit" className="cta" disabled={!!busy || !email.includes("@") || password.length < 8}>
              {busy === "signin" ? <span className="spinner" aria-hidden /> : "Sign in"} <ArrowRight size={18} aria-hidden />
            </button>
            <button
              type="button"
              className="link-btn"
              disabled={!!busy || !email.includes("@") || password.length < 8}
              onClick={() =>
                attempt("signup", async () => {
                  const mailed = await cloud.signUp(email.trim(), password);
                  if (mailed) toast("info", CONFIRM_MAIL_NOTICE);
                })
              }
            >
              Create an account
            </button>
            <button type="button" className="link-btn" disabled={!!busy || !email.includes("@")} onClick={() => attempt("forgot", async () => { await cloud.forgotPassword(email.trim()); toast("info", PASSWORD_MAIL_NOTICE); })}>
              Forgot password?
            </button>
          </form>
        )}
        {step === "code" && (
          <form
            className="welcome-body"
            key="code"
            onSubmit={(e) => {
              e.preventDefault();
              void attempt("code", () => cloud.enterCode(code));
            }}
          >
            <h1>Two-step login</h1>
            <p className="welcome-sub">Enter the 6 digits from your authenticator app.</p>
            <label className="welcome-field">
              <input inputMode="numeric" autoComplete="one-time-code" placeholder="123456" value={code} onChange={(e) => setCode(e.target.value)} />
            </label>
            {problem && (
              <p className="welcome-problem" role="alert">
                {problem}
              </p>
            )}
            <button type="submit" className="cta" disabled={!!busy || code.replace(/\s/g, "").length < 6}>
              Continue <ArrowRight size={18} aria-hidden />
            </button>
          </form>
        )}
        {step === "name" && (
          <form
            className="welcome-body"
            key="name"
            onSubmit={(e) => {
              e.preventDefault();
              void saveName(true);
            }}
          >
            <input ref={pictureInput} type="file" accept="image/png,image/jpeg,image/webp,image/gif,image/bmp" hidden onChange={(e) => { void choosePicture(e.target.files?.[0]); e.target.value = ""; }} />
            <button type="button" className="avatar-big" aria-label="Choose a profile picture from your files" title="Choose a profile picture" onClick={() => pictureInput.current?.click()}>
              {settings.general.profilePicture ? <img src={settings.general.profilePicture} alt="" draggable={false} /> : <User size={44} aria-hidden />}
              <span className="avatar-edit" aria-hidden>
                <Pencil size={14} />
              </span>
            </button>
            <h1>What should we call you?</h1>
            <p className="welcome-sub">Choose a display name to personalise your experience.</p>
            <label className="welcome-field">
              <User size={18} aria-hidden />
              <input autoFocus maxLength={40} placeholder="Enter your name or username" value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            <button type="submit" className="cta" disabled={!name.trim()}>
              Continue <ArrowRight size={18} aria-hidden />
            </button>
            <button type="button" className="link-btn" onClick={() => void saveName(false)}>
              Skip for now
            </button>
          </form>
        )}
        {step === "permissions" && (
          <div className="welcome-body" key="permissions">
            <h1>What voice typing needs</h1>
            <p className="welcome-sub">Allow these now, so you can speak instead of typing in any app. Each button opens the right page; then come back here.</p>
            <PhonePermissions />
            <button type="button" className="cta" onClick={() => setStep("done")}>
              Continue <ArrowRight size={18} aria-hidden />
            </button>
            <button type="button" className="link-btn" onClick={() => setStep("done")}>
              Do this later
            </button>
            <p className="welcome-terms">You find the same list under Voice Typing.</p>
          </div>
        )}
        {step === "done" && (
          <div className="welcome-body" key="done">
            <AnimatedLogo className="welcome-logo" size={96} />
            <h1>{settings.general.profileName ? `You are all set, ${settings.general.profileName}` : "You are all set"}</h1>
            <p className="welcome-sub">
              {isAndroid ? (
                "Connect an AI provider under AI Providers. Then tap a text box in any app, tap the floating dot and speak."
              ) : (
                <>
                  Press <kbd>{settings.voice.shortcuts.toggle}</kbd> in any app to type with your voice. Add a speech model or an AI provider under AI Providers to get going.
                </>
              )}
            </p>
            <button type="button" className="cta" onClick={() => void finish()}>
              Open Voiscription <ArrowRight size={18} aria-hidden />
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
