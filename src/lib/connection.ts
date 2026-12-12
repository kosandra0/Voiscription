// What the "no internet" message says: it depends on which tasks use a cloud provider and whether an offline model is there.
import type { AppSettings, LocalStatus } from "./tauri";

export interface OfflineMessage {
  text: string;
  /** Offer a button that changes voice typing and files to the offline model. */
  canSwitch: boolean;
}

export function offlineMessage(ai: AppSettings["ai"], local: LocalStatus | null): OfflineMessage {
  const installed = !!local?.engineInstalled && local.models.some((m) => m.installed);
  const cloud = [ai.liveProvider !== "local" && "Voice typing", ai.fileProvider !== "local" && "transcribing files"].filter(Boolean) as string[];
  const rest = "AI enhancement and translation need the internet.";
  if (!cloud.length) return { text: `Voice typing and files go on with your offline speech model. ${rest}`, canSwitch: false };
  const what = cloud.join(" and ");
  const stopped = `The AI providers cannot work without it: ${what[0].toLowerCase()}${what.slice(1)}, AI enhancement and translation wait until you are connected again.`;
  return installed
    ? { text: `${stopped} The speech models on this PC work without internet.`, canSwitch: true }
    : { text: `${stopped} To be able to work offline next time, download a speech model under AI Providers.`, canSwitch: false };
}
