// One place for the icons of the interface: the owner's icon kit, drawn inline so they follow the text colour (`currentColor`)
// and therefore every theme, and the idle, hover, active and disabled states of the control they sit in.
import type { CSSProperties } from "react";
import type { Page } from "../store";
import { ICON_SHAPES, type IconId } from "./iconShapes";

export type { IconId };

type Props = {
  size?: number;
  className?: string;
  style?: CSSProperties;
  /** Icons next to a text are decoration; set a label only for an icon that stands alone. */
  title?: string;
  "aria-hidden"?: boolean | "true" | "false";
  // Accepted so that old call sites keep working; the kit has one stroke weight on purpose.
  strokeWidth?: number;
  fill?: string;
  color?: string;
};

export function Icon({ id, size = 18, className, style, title, color, ...rest }: Props & { id: IconId }) {
  const hidden = rest["aria-hidden"] ?? (title ? undefined : true);
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.75}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className ? `kit-icon ${className}` : "kit-icon"}
      style={color ? { ...style, color } : style}
      role={hidden ? undefined : "img"}
      aria-label={hidden ? undefined : title}
      aria-hidden={hidden || undefined}
      focusable="false"
      dangerouslySetInnerHTML={{ __html: ICON_SHAPES[id] }}
    />
  );
}

/** The same icon as a component, for places that pass an icon component around. */
export function kit(id: IconId) {
  const Kit = (props: Props) => <Icon id={id} {...props} />;
  Kit.displayName = `Icon(${id})`;
  return Kit;
}

// Controls shared by many pages (read, write, play, search …).
export const Play = kit("play");
export const Pause = kit("pause");
export const Stop = kit("stop");
export const Search = kit("search");
export const Copy = kit("copy");
export const ExternalLink = kit("external-link");
export const CloudIcon = kit("cloud");
export const ChevronRight = kit("chevron-right");
export const CheckCircle = kit("check-circle");
export const Upload = kit("upload");
export const Filter = kit("filter");
export const ClearHistory = kit("clear-history");
export const Transcript = kit("recent-transcript");

/** The icon of every page. The sidebar and the heading of the page both read this, so they can never differ. */
export const PAGE_ICON: Record<Page, IconId> = {
  dashboard: "dashboard",
  voice: "voice-typing",
  studio: "recording-studio",
  files: "transcribe-files",
  library: "library",
  enhance: "ai-enhancement",
  statistics: "statistics",
  cloud: "account-management",
  providers: "ai-providers",
  settings: "settings",
  guide: "guide",
  updates: "update-log",
  about: "about",
};
