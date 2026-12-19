import { useState } from "react";
import { cloud } from "../lib/cloud";
import { errorMessage } from "../lib/tauri";
import { isAndroid } from "../lib/platform";
import { useStore } from "../store";
import { Button, Modal } from "./ui";

/** The reminder about a newer version: a pop-up once per version and run, and a banner that stays until it is dealt with. */
export function UpdateBanner() {
  const update = useStore((s) => s.update);
  const prompt = useStore((s) => s.updatePrompt);
  const toast = useStore((s) => s.toast);
  const [installing, setInstalling] = useState(false);
  // The version whose pop-up was closed in this run, so it does not come back every few hours.
  const [closed, setClosed] = useState("");
  if (!update?.available) return null;
  const version = update.available.version;
  const failed = (e: unknown) => toast("error", errorMessage(e));
  const install = async () => {
    if (isAndroid) {
      cloud.openUpdatePage().catch(failed);
      return;
    }
    setInstalling(true);
    try {
      // The app closes and opens again when this succeeds.
      await cloud.installUpdate();
    } catch (e) {
      failed(e);
    }
    setInstalling(false);
  };
  const close = () => {
    setClosed(version);
    useStore.setState({ updatePrompt: false });
  };
  const popup = prompt || (!update.snoozed && closed !== version);
  return (
    <>
      {popup && (
        <Modal
          title="A new version is available"
          onClose={() => !installing && close()}
          footer={
            <>
              {!isAndroid && (
                <Button variant="ghost" disabled={installing} onClick={() => cloud.openUpdatePage().catch(failed)}>
                  Download page
                </Button>
              )}
              <Button
                variant="ghost"
                disabled={installing}
                onClick={() => {
                  close();
                  cloud.remindLater().catch(failed);
                }}
              >
                Remind me later
              </Button>
              <Button variant="primary" busy={installing} onClick={install}>
                Update now
              </Button>
            </>
          }
        >
          <p>
            <strong>Voiscription {version}</strong> is ready. You have {update.current}.
          </p>
          <p className="muted">
            {isAndroid
              ? "Update now opens the download on the Voiscription website. Open the downloaded file to install it over this version; your settings, transcripts and recordings stay as they are."
              : "Update now downloads it, checks its signature and installs it. The app closes and opens again; your settings, transcripts and recordings stay as they are. Finish any recording or voice typing first."}
          </p>
        </Modal>
      )}
      {!update.snoozed && (
        <div className="update-banner" role="status">
          <p>
            <strong>Version {version} is available.</strong> You have {update.current}.
          </p>
          <Button size="sm" variant="primary" busy={installing} onClick={install}>
            Update now
          </Button>
          {!isAndroid && (
            <Button size="sm" onClick={() => cloud.openUpdatePage().catch(failed)}>
              Download
            </Button>
          )}
          <Button size="sm" variant="ghost" disabled={installing} onClick={() => cloud.remindLater().catch(failed)}>
            Remind me later
          </Button>
        </div>
      )}
    </>
  );
}
