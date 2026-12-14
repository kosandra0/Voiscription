// The round profile mark: the chosen picture, or the first letter of the name.
import { useStore } from "../store";

export function initialOf(name: string): string {
  return ([...name.trim()][0] ?? "V").toUpperCase();
}

export function Avatar({ className = "avatar-mark" }: { className?: string }) {
  const name = useStore((s) => s.settings?.general.profileName ?? "");
  const picture = useStore((s) => s.settings?.general.profilePicture ?? "");
  return picture ? <img className={className} src={picture} alt="" draggable={false} /> : <span className={className}>{initialOf(name)}</span>;
}
