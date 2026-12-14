// Display name and profile picture. Lives on the Account Management page; the avatar at the top right opens it.
import { useEffect, useRef, useState } from "react";
import { ImagePlus, Trash2 } from "lucide-react";
import { useStore } from "../store";
import { Button, Card } from "./ui";
import { Avatar } from "./Avatar";
import { pictureFromFile } from "../lib/avatar";
import { errorMessage } from "../lib/tauri";

export function ProfileCard() {
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const saved = settings.general.profileName;
  const [name, setName] = useState(saved);
  const file = useRef<HTMLInputElement>(null);
  useEffect(() => setName(saved), [saved]);

  const saveName = () => {
    const v = name.trim();
    if (v === saved) return;
    void update((s) => void (s.general.profileName = v)).then(() => toast("success", v ? "Display name saved." : "Display name removed."));
  };
  const pick = async (f: File | undefined) => {
    if (!f) return;
    try {
      const pic = await pictureFromFile(f);
      await update((s) => void (s.general.profilePicture = pic));
      toast("success", "Profile picture saved.");
    } catch (e) {
      toast("error", errorMessage(e));
    }
  };

  return (
    <Card title="Profile" description="Your display name and picture. With sync on, they follow your account to every PC where you sign in.">
      <div className="profile-row">
        <div className="profile-pic">
          <Avatar className="profile-avatar" />
        </div>
        <div className="profile-fields">
          <label className="field-label" htmlFor="display-name">
            Display name
          </label>
          <div className="profile-name">
            <input
              id="display-name"
              className="input"
              value={name}
              maxLength={40}
              placeholder="What should we call you?"
              onChange={(e) => setName(e.target.value)}
              onBlur={saveName}
              onKeyDown={(e) => e.key === "Enter" && (e.currentTarget.blur(), undefined)}
            />
            <Button size="sm" disabled={name.trim() === saved} onClick={saveName}>
              Save name
            </Button>
          </div>
          <p className="hint">Shown in the greeting on the dashboard: “Good morning, {name.trim() || saved || "your name"}”.</p>
          <div className="row">
            <input ref={file} type="file" accept="image/png,image/jpeg,image/webp,image/gif,image/bmp" hidden onChange={(e) => { void pick(e.target.files?.[0]); e.target.value = ""; }} />
            <Button size="sm" icon={<ImagePlus size={16} aria-hidden />} onClick={() => file.current?.click()}>
              Choose a picture
            </Button>
            {settings.general.profilePicture && (
              <Button size="sm" variant="ghost" icon={<Trash2 size={16} aria-hidden />} onClick={() => void update((s) => void (s.general.profilePicture = ""))}>
                Remove picture
              </Button>
            )}
          </div>
        </div>
      </div>
    </Card>
  );
}
