// Converts keyboard events into accelerator strings ("Ctrl+Shift+Space") for the shortcut recorder.

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta", "OS", "AltGraph"]);

export interface KeyLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

function keyName(e: KeyLike): string | null {
  const code = e.code;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  if (/^Numpad[0-9]$/.test(code)) return code;
  const map: Record<string, string> = {
    Space: "Space",
    Enter: "Enter",
    Tab: "Tab",
    Backquote: "`",
    Minus: "-",
    Equal: "=",
    BracketLeft: "[",
    BracketRight: "]",
    Backslash: "\\",
    Semicolon: ";",
    Quote: "'",
    Comma: ",",
    Period: ".",
    Slash: "/",
    ArrowUp: "Up",
    ArrowDown: "Down",
    ArrowLeft: "Left",
    ArrowRight: "Right",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    Insert: "Insert",
    Delete: "Delete",
    Pause: "Pause",
    ScrollLock: "ScrollLock",
    Escape: "Escape",
    NumpadDecimal: "NumpadDecimal",
    NumpadAdd: "NumpadAdd",
    NumpadSubtract: "NumpadSubtract",
    NumpadMultiply: "NumpadMultiply",
    NumpadDivide: "NumpadDivide",
    NumpadEnter: "NumpadEnter",
    MediaPlayPause: "MediaPlayPause",
    MediaStop: "MediaStop",
    MediaTrackNext: "MediaTrackNext",
    MediaTrackPrevious: "MediaTrackPrevious",
    AudioVolumeMute: "AudioVolumeMute",
    AudioVolumeDown: "AudioVolumeDown",
    AudioVolumeUp: "AudioVolumeUp",
  };
  return map[code] ?? null;
}

/** Keys that type nothing, so they may stand alone as the cancel key, which is taken only while voice typing runs. */
const ALONE = new Set(["Escape", "Pause", "ScrollLock", "Insert", "Delete", "Home", "End", "PageUp", "PageDown"]);

/**
 * Returns an accelerator, `null` while only modifiers are held, or `{ error }` for keys that
 * cannot be used.
 */
export function acceleratorFromEvent(e: KeyLike, single = false): string | null | { error: string } {
  if (MODIFIER_KEYS.has(e.key)) return null;
  const key = keyName(e);
  if (!key) return { error: "Windows does not let apps use that key in a shortcut. Letters, numbers, the number pad, F1 to F24, arrows and media keys work." };
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Win");
  const isFn = /^(F\d+$|Media|AudioVolume)/.test(key);
  if (mods.length === 0 && single && ALONE.has(key)) return key;
  if (mods.length === 0 && !isFn) return { error: single ? "Use Esc, Pause, Insert or another key that types nothing, a function key, or add Ctrl, Alt or Win." : "Add a modifier (Ctrl, Alt, Shift or Win), or use a function key." };
  if (mods.length === 1 && mods[0] === "Shift" && !isFn) return { error: "Shift alone would block typing. Add Ctrl or Alt." };
  return [...mods, key].join("+");
}

/** What is printed on the key, where its name in the settings is a technical one. */
const LABELS: Record<string, string> = {
  NumpadDecimal: "Num .",
  NumpadAdd: "Num plus",
  NumpadSubtract: "Num −",
  NumpadMultiply: "Num ×",
  NumpadDivide: "Num ÷",
  NumpadEnter: "Num Enter",
  PageUp: "Page Up",
  PageDown: "Page Down",
  ScrollLock: "Scroll Lock",
  MediaPlayPause: "Play/Pause",
  MediaStop: "Media Stop",
  MediaTrackNext: "Next Track",
  MediaTrackPrevious: "Previous Track",
  AudioVolumeMute: "Mute",
  AudioVolumeDown: "Volume Down",
  AudioVolumeUp: "Volume Up",
};

export function prettyShortcut(accel: string): string[] {
  return accel ? accel.split("+").map((k) => LABELS[k] ?? k.replace(/^Numpad(?=\d$)/, "Num ")) : [];
}
