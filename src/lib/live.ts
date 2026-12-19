// Wording for the state of a voice typing session, shared by the main window and the widget.
import type { DictationStatePayload } from "./tauri";
import { PROVIDER_NAMES } from "./formatting";
import { HERE, isAndroid } from "./platform";

/** A phone has no shortcuts. */
const HOW_TO_START = isAndroid
  ? "Tap the microphone, or use the floating dot or the voice keyboard in any app."
  : "Click into a text box in any app, then press your shortcut.";

/** Short names that fit a status line. */
const SHORT: Record<string, string> = { gemini: "Gemini", anthropic: "Claude", qwen: "Qwen" };

export function shortProvider(id: string): string {
  return SHORT[id] ?? PROVIDER_NAMES[id] ?? "the provider";
}

/** "Listening" appears only once the provider (or the local model) is ready for audio. */
export function stateTitle(d: Pick<DictationStatePayload, "state" | "stage" | "provider"> | null): string {
  switch (d?.state) {
    case "connecting":
      return d.stage === "loadingModel" ? "Loading the speech model…" : `Connecting to ${shortProvider(d.provider)}…`;
    case "listening":
      return d.stage === "reconnecting" ? `Reconnecting to ${shortProvider(d.provider)}…` : "Listening";
    case "finishing":
      return "Finishing the last words…";
    case "error":
      return "Stopped because of a problem";
    case "cancelled":
      return "Cancelled";
    default:
      return "Ready";
  }
}

/** A session that ended normally without a single word. */
export const NO_WORDS = "No words were recognised. Keep speaking for a moment, and check the microphone if this happens again.";

export function stateHint(d: (Pick<DictationStatePayload, "state" | "stage" | "provider" | "lagMs"> & { text?: string | null; mode?: string }) | null): string {
  switch (d?.state) {
    case "connecting":
      switch (d.stage) {
        case "loadingModel":
          return "Reading the model from disk. What you say now is kept and transcribed when it is ready.";
        case "awaitingSetupComplete":
          return "Connected. Waiting for the session to be confirmed. No audio has been sent yet.";
        case "sendingSetup":
          return "Connected. Setting up the session. No audio has been sent yet.";
        default:
          return `What you say now is kept on ${HERE} and sent once the session is confirmed.`;
      }
    case "listening":
      if (d.stage === "reconnecting") return `Keep speaking: audio is kept on ${HERE} until the connection is back.`;
      return d.lagMs ? `${isAndroid ? "This phone" : "This PC"} is ${Math.round(d.lagMs / 1000)} s behind. Nothing is lost; pause to let it catch up.` : (d.mode === "preview" ? "Your words are shown here only." : isAndroid ? "Speak. Tap the button again to stop." : "Click into any text box: confirmed phrases are typed there.");
    case "finishing":
      return d.provider === "local" ? "Transcribing what you said last." : "Waiting for the provider to confirm what you said last.";
    case "cancelled":
      return "Nothing more will be typed.";
    case "idle":
      if (d.text === "") return NO_WORDS;
      return HOW_TO_START;
    default:
      return HOW_TO_START;
  }
}
