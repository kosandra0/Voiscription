// Notifications, help and the account, at the top right of the dashboard.
import { Bell, CircleHelp } from "lucide-react";
import { useStore } from "../store";
import { Avatar } from "./Avatar";

export function HeaderTools() {
  const go = useStore((s) => s.go);
  const update = useStore((s) => s.update);
  const name = useStore((s) => s.settings?.general.profileName ?? "");
  return (
    <div className="header-tools">
      <button type="button" className="round-btn" aria-label={update?.available ? "A new version is available" : "Update log"} title={update?.available ? "A new version is available" : "Update log"} onClick={() => go("updates")}>
        <Bell size={18} aria-hidden />
        {update?.available && <span className="round-dot" aria-hidden />}
      </button>
      <button type="button" className="round-btn" aria-label="Guide" title="Guide" onClick={() => go("guide")}>
        <CircleHelp size={18} aria-hidden />
      </button>
      <button type="button" className="avatar" aria-label="Account" title={name ? `${name} · Account Management` : "Account Management"} onClick={() => go("cloud")}>
        <Avatar />
      </button>
    </div>
  );
}
