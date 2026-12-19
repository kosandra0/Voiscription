// Android only: the floating button that types into other apps. Two Android permissions come first; each opens
// Android's own settings page, and the status is read again when the user comes back.
import { useCallback, useEffect, useState } from "react";
import { CircleCheck } from "lucide-react";
import { api, errorMessage, type DotLook, type PhoneStatus } from "../lib/tauri";
import { setDotLook } from "../lib/phone";
import { Badge, Button, Card, Range, Segmented, Toggle } from "./ui";

export function FloatingButtonCard() {
  const [status, setStatus] = useState<PhoneStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [look, setLook] = useState<DotLook | null>(null);
  useEffect(() => {
    api.phoneDotLook().then(setLook).catch(() => {});
  }, []);
  const changeLook = (next: DotLook) => {
    setLook(next);
    setDotLook(next).catch((e) => setError(errorMessage(e)));
  };

  const read = useCallback(() => {
    api.phoneStatus().then(setStatus).catch(() => {});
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

  if (!status?.android) return null;
  const ready = status.overlay;

  const setBubble = async (on: boolean) => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await api.phoneSetBubble(on));
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const step = (done: boolean, title: string, text: string, which: "overlay" | "keyboard" | "pick", button = "Open settings") => (
    <li className="phone-step" data-done={done || undefined}>
      <div>
        <strong>
          {done && <CircleCheck size={16} aria-hidden />} {title}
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

  return (
    <>
      <Card
        title="Voiscription voice keyboard"
        actions={<Badge tone={status.chosen ? "good" : status.keyboard ? "accent" : "warn"}>{status.chosen ? "In use" : status.keyboard ? "Turned on" : "Off"}</Badge>}
        description="Types what you say into any app. Tap a text box, switch to the Voiscription keyboard, tap the microphone and speak. The globe key switches back to your usual keyboard."
      >
        <ol className="phone-steps">
          {step(status.keyboard, "Turn on the keyboard", "In Android's keyboard settings, turn on \"Voiscription voice\". Android warns that a keyboard can see what you type: Voiscription only writes your dictated words and never sends what you type.", "keyboard")}
          {step(status.chosen, "Switch to it while typing", "Tap the keyboard icon at the bottom of the screen, or use this button, and choose Voiscription voice.", "pick", "Choose keyboard")}
        </ol>
      </Card>
      <Card
        title="Floating dot"
        actions={<Badge tone={status.bubble ? "good" : ready ? "accent" : "warn"}>{status.bubble ? "On" : ready ? "Ready" : "Needs 1 permission"}</Badge>}
        description="A small see-through dot over all your apps. Tap it and speak; tap again to stop. With the Voiscription keyboard open, your words are typed where the cursor is; otherwise they are copied, ready to paste. Drag it to move it, hold it to open Voiscription."
      >
        <ol className="phone-steps">
          {step(status.overlay, "Display over other apps", "Lets the dot stay on the screen in every app.", "overlay")}
        </ol>
        {error && (
          <p className="field-error" role="alert">
            {error}
          </p>
        )}
        <div className="row">
          <Button variant={status.bubble ? "secondary" : "primary"} busy={busy} disabled={!status.overlay && !status.bubble} onClick={() => void setBubble(!status.bubble)}>
            {status.bubble ? "Hide floating dot" : "Show floating dot"}
          </Button>
          <Button variant="ghost" size="sm" onClick={() => void api.phoneOpenSetting("battery")}>
            Battery settings
          </Button>
          <Button variant="ghost" size="sm" onClick={() => void api.phoneOpenSetting("autostart")}>
            Autostart
          </Button>
        </div>
      <Toggle
        label="Keep the dot after closing Voiscription"
        hint={
          status.keep
            ? "When you remove Voiscription from Recent apps, the dot stays and voice typing keeps working. To close everything, tap Exit in the dot's notification. On Xiaomi phones also allow Autostart and choose No restrictions in Battery settings."
            : "The dot disappears when you remove Voiscription from Recent apps."
        }
        checked={status.keep}
        onChange={(on) => api.phoneSetKeepDot(on).then(setStatus).catch((e) => setError(errorMessage(e)))}
      />
      {look && (
        <div className="dot-look">
          <h3>How the dot looks</h3>
          <p className="muted">It takes the colours of your theme. While you speak it opens into a small glass pill.</p>
          <Segmented
            ariaLabel="Dot style"
            value={look.style}
            onChange={(style) => changeLook({ ...look, style })}
            options={[
              { value: "glass", label: "Glass dot" },
              { value: "ring", label: "Ring" },
              { value: "mic", label: "With mic" },
            ]}
          />
          <label className="field">
            <span className="field-label">Size: {look.size} dp</span>
            <Range min={10} max={36} step={1} value={look.size} onChange={(e) => changeLook({ ...look, size: Number(e.currentTarget.value) })} />
          </label>
          <label className="field">
            <span className="field-label">Visible: {Math.round(look.opacity * 100)} %</span>
            <Range min={20} max={100} step={5} value={Math.round(look.opacity * 100)} onChange={(e) => changeLook({ ...look, opacity: Number(e.currentTarget.value) / 100 })} />
          </label>
        </div>
      )}
      <p className="muted">If the dot disappears after a while, allow Voiscription to run in the background in Battery settings.</p>
    </Card>
    </>
  );
}
