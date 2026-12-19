// Android only: the floating button that types into other apps. Two Android permissions come first; each opens
// Android's own settings page, and the status is read again when the user comes back.
import { useEffect, useState } from "react";
import { api, errorMessage, type DotLook, type PhoneStatus } from "../lib/tauri";
import { setDotLook } from "../lib/phone";
import { OtherVersion, PhoneStep, RestrictedHelp, TypingStep, usePhoneStatus } from "./PhonePermissions";
import { Badge, Button, Card, Range, Segmented, Toggle } from "./ui";

/** What a tap on the dot does with the words. */
function DotWords({ status, onStatus }: { status: PhoneStatus; onStatus: (s: PhoneStatus) => void }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="dot-look">
      <h3>When you tap the dot</h3>
      <Segmented
        ariaLabel="What the dot does with your words"
        value={status.copies ? "copy" : "type"}
        onChange={(v) => api.phoneSetDotCopies(v === "copy").then(onStatus).catch((e) => setError(errorMessage(e)))}
        options={[
          { value: "type", label: "Type into text box" },
          { value: "copy", label: "Copy the text" },
        ]}
      />
      <p className="muted">
        {status.copies
          ? "Your words are copied when you stop. Hold a text box and tap Paste."
          : status.typing
            ? "Tap the text box, then the dot, and speak: your words are typed where the cursor is. Tap the dot again to stop. Your keyboard stays as it is."
            : status.keyboard
            ? "Tap the text box, then the dot, and choose Voiscription voice in Android's list. Speak: your words appear where the cursor is, and your usual keyboard comes back when you stop."
            : status.direct
              ? "Turn on Voiscription typing first (above): without it, your words are copied instead."
              : "Turn on the Voiscription voice keyboard first: without it, your words are copied instead."}
      </p>
      {error && (
        <p className="field-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** The same choice in Settings. */
export function DotWordsCard() {
  const [status, setStatus] = useState<PhoneStatus | null>(null);
  useEffect(() => {
    api.phoneStatus().then(setStatus).catch(() => {});
  }, []);
  return status?.android ? (
    <Card title="Floating dot">
      <DotWords status={status} onStatus={setStatus} />
    </Card>
  ) : null;
}

export function FloatingButtonCard() {
  const { status, setStatus, error, setError } = usePhoneStatus();
  const [busy, setBusy] = useState(false);
  const [look, setLook] = useState<DotLook | null>(null);
  useEffect(() => {
    api.phoneDotLook().then(setLook).catch(() => {});
  }, []);
  const changeLook = (next: DotLook) => {
    setLook(next);
    setDotLook(next).catch((e) => setError(errorMessage(e)));
  };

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

  return (
    <>
      <Card
        title={status.direct ? "Voice keyboard (optional)" : "Voiscription voice keyboard"}
        actions={<Badge tone={status.chosen ? "good" : status.keyboard || status.direct ? "accent" : "warn"}>{status.chosen ? "In use" : status.keyboard ? "Turned on" : "Off"}</Badge>}
        description="Types what you say into any app. Tap a text box, switch to the Voiscription keyboard, tap the microphone and speak. The globe key switches back to your usual keyboard."
      >
        <ol className="phone-steps">
          <PhoneStep
            done={status.keyboard}
            title="Turn on the keyboard"
            text={'In Android\'s keyboard settings, turn on "Voiscription voice". Android warns that a keyboard can see what you type: Voiscription only writes your dictated words and never sends what you type.'}
            which="keyboard"
          />
          <PhoneStep done={status.chosen} title="Switch to it while typing" text="Tap the keyboard icon at the bottom of the screen, or use this button, and choose Voiscription voice." which="pick" button="Choose keyboard" />
        </ol>
      </Card>
      <Card
        title="Floating dot"
        actions={<Badge tone={status.bubble ? "good" : ready ? "accent" : "warn"}>{status.bubble ? "On" : ready ? "Ready" : "Needs 1 permission"}</Badge>}
        description="A small see-through dot over all your apps. Tap it and speak; tap again to stop. Drag it to move it, hold it to open Voiscription."
      >
        <ol className="phone-steps">
          <PhoneStep done={status.overlay} title="Display over other apps" text="Lets the dot stay on the screen in every app." which="overlay" />
          {status.direct && <TypingStep status={status} />}
        </ol>
        {(!status.overlay || (status.direct && !status.typing)) && <RestrictedHelp />}
        {!(status.direct && status.typing) && <OtherVersion status={status} />}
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
      <DotWords status={status} onStatus={setStatus} />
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
