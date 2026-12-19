// Android only: what voice typing needs, one line per permission. Each button asks, or opens the right page of Android's
// settings; the list is read again when the user comes back.
import { useCallback, useEffect, useState } from "react";
import { CircleCheck } from "lucide-react";
import { api, errorMessage, type PhoneSetting, type PhoneStatus } from "../lib/tauri";
import { Button } from "./ui";

/** Shown until the status could be read once, so the sections never disappear. */
const UNKNOWN: PhoneStatus = {
  android: true, overlay: false, keyboard: false, bubble: false, keep: true, chosen: false, copies: false,
  direct: false, typing: false, microphone: false, notifications: false, battery: false,
};

/** The phone's permissions, read again whenever the app is back on the screen. */
export function usePhoneStatus() {
  const [status, setStatus] = useState<PhoneStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const read = useCallback(() => {
    api.phoneStatus().then(setStatus).catch((e) => {
      setStatus((s) => s ?? UNKNOWN);
      setError(errorMessage(e));
    });
  }, []);
  useEffect(() => {
    read();
    const again = () => document.visibilityState === "visible" && read();
    document.addEventListener("visibilitychange", again);
    window.addEventListener("focus", read);
    return () => {
      document.removeEventListener("visibilitychange", again);
      window.removeEventListener("focus", read);
    };
  }, [read]);
  return { status, setStatus, error, setError };
}

export function PhoneStep({ done, title, text, which, button = "Open settings" }: { done: boolean; title: string; text: string; which: PhoneSetting; button?: string }) {
  return (
    <li className="phone-step" data-done={done || undefined}>
      <div>
        <strong>
          {done && <CircleCheck size={16} aria-label="Done:" />} {title}
        </strong>
        <p className="muted">{text}</p>
      </div>
      {!done && (
        <Button size="sm" onClick={() => void api.phoneOpenSetting(which)}>
          {button}
        </Button>
      )}
    </li>
  );
}

/** Newer Android versions hold some permissions back for apps that did not come from an app store. */
export function RestrictedHelp() {
  return (
    <div className="phone-step">
      <div>
        <strong>Is a switch grey, or does Android say "Access denied"?</strong>
        <p className="muted">
          Newer Android versions hold some permissions back for apps that were not installed from an app store. If you trust Voiscription: open App info, tap the three dots at the top right, choose Allow
          restricted settings (on vivo and iQOO: Remove setting restrictions), and then turn the switch on. If the three dots are not there, the restriction is already gone. Android also blocks this during a phone call: end the call first.
        </p>
      </div>
      <Button size="sm" onClick={() => void api.phoneOpenSetting("app")}>
        App info
      </Button>
    </div>
  );
}

/** The two Android versions: each names the other one, for people who need it. Both keep the same account and data. */
export function OtherVersion({ status }: { status: PhoneStatus }) {
  return (
    <div className="phone-step">
      <div>
        <strong>{status.direct ? "Does Android not let you turn on Voiscription typing?" : "Should the dot type without the keyboard?"}</strong>
        <p className="muted">
          {status.direct
            ? "Some phones block this permission for apps from a website. Use the standard version then: it writes through the Voiscription voice keyboard. Download it and install it over this one; your account, keys and transcripts stay."
            : "The direct-typing version writes straight into the text box and your keyboard stays as it is. It needs Android's Accessibility permission, and Google Play Protect may block its installation. If that happens, stay with this version."}
        </p>
      </div>
      <Button size="sm" onClick={() => void api.openAboutLink(status.direct ? "android" : "android-direct")}>
        {status.direct ? "Get the standard version" : "Read more"}
      </Button>
    </div>
  );
}

export function TypingStep({ status }: { status: PhoneStatus }) {
  return status.direct ? (
    <PhoneStep
      done={status.typing}
      title="Type into other apps"
      text="Lets the dot write into the text box you are using, without changing your keyboard. In Android's accessibility settings, open Voiscription typing (often under Installed or Downloaded apps) and turn it on. Voiscription only uses the text box with the cursor, only to write your words; its text is never saved or sent."
      which="typing"
    />
  ) : (
    <PhoneStep
      done={status.keyboard}
      title="Voiscription voice keyboard"
      text="Writes your words into other apps. Turn on Voiscription voice in Android's keyboard settings. Android warns that a keyboard can see what you type: Voiscription only writes your dictated words."
      which="keyboard"
    />
  );
}

/** The whole list for the first start. */
export function PhonePermissions() {
  const { status, setStatus, error, setError } = usePhoneStatus();
  const [busy, setBusy] = useState(false);
  if (!status) return null;
  const showDot = async () => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await api.phoneSetBubble(true));
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="welcome-permissions">
      <ol className="phone-steps">
        <PhoneStep done={status.microphone} title="Microphone" text="Needed to hear you. Nothing works without it." which="microphone" button="Allow" />
        <PhoneStep done={status.overlay} title="Display over other apps" text="Keeps the small floating dot on the screen in every app. Choose Voiscription in the list if Android shows one." which="overlay" />
        <TypingStep status={status} />
        <PhoneStep done={status.notifications} title="Notifications" text="Shows that the dot is on, and tells you about new versions." which="notifications" button="Allow" />
        <PhoneStep done={status.battery} title="Run in the background" text="So Android does not close the dot after a while. Find Voiscription in the list and choose Don't optimise or Unrestricted." which="battery" />
      </ol>
      {(!status.overlay || (status.direct && !status.typing)) && <RestrictedHelp />}
      {status.direct && !status.typing && <OtherVersion status={status} />}
      {error && (
        <p className="welcome-problem" role="alert">
          {error}
        </p>
      )}
      {status.microphone && status.overlay && !status.bubble && (
        <Button busy={busy} onClick={() => void showDot()}>
          Show the floating dot
        </Button>
      )}
    </div>
  );
}
