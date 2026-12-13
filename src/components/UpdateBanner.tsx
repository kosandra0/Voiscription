import { useState } from "react";
import { cloud } from "../lib/cloud";
import { errorMessage } from "../lib/tauri";
import { useStore } from "../store";
import { Button } from "./ui";

/** The reminder about a newer version. */
export function UpdateBanner() {
  const update = useStore((s) => s.update);
  const toast = useStore((s) => s.toast);
  const [installing, setInstalling] = useState(false);
  if (!update?.available || update.snoozed) return null;
  const failed = (e: unknown) => toast("error", errorMessage(e));
  return (
    <div className="update-banner" role="status">
      <p>
        <strong>Version {update.available.version} is available.</strong> You have {update.current}.
      </p>
      <Button
        size="sm"
        variant="primary"
        busy={installing}
        onClick={async () => {
          setInstalling(true);
          try {
            // The app closes and opens again when this succeeds.
            await cloud.installUpdate();
          } catch (e) {
            failed(e);
          }
          setInstalling(false);
        }}
      >
        Update now
      </Button>
      <Button size="sm" onClick={() => cloud.openUpdatePage().catch(failed)}>
        Download
      </Button>
      <Button size="sm" variant="ghost" disabled={installing} onClick={() => cloud.remindLater().catch(failed)}>
        Remind me later
      </Button>
    </div>
  );
}
