// Notifications, help and the account, at the top right of the dashboard.
import { Icon } from "./Icon";
import { useStore } from "../store";
import { Avatar } from "./Avatar";

export function HeaderTools() {
  const go = useStore((s) => s.go);
  const update = useStore((s) => s.update);
  const name = useStore((s) => s.settings?.general.profileName ?? "");
  return (
    <div className="header-tools">
      <button type="button" className="round-btn" aria-label={update?.available ? "A new version is available" : "Update log"} title={update?.available ? "A new version is available" : "Update log"} onClick={() => go("updates")}>
        <Icon id="notifications" size={18} />
        {update?.available && <span className="round-dot" aria-hidden />}
      </button>
      <button type="button" className="round-btn" aria-label="Guide" title="Guide" onClick={() => go("guide")}>
        <Icon id="help" size={18} />
      </button>
      <button type="button" className="avatar" aria-label="Account" title={name ? `${name} · Account Management` : "Account Management"} onClick={() => go("cloud")}>
        <Avatar />
      </button>
    </div>
  );
}
