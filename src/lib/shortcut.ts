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
  };
  return map[code] ?? null;
}

/**
 * Returns an accelerator, `null` while only modifiers are held, or `{ error }` for keys that
 * cannot be used.
 */
export function acceleratorFromEvent(e: KeyLike): string | null | { error: string } {
  if (MODIFIER_KEYS.has(e.key)) return null;
  const key = keyName(e);
  if (!key) return { error: "That key cannot be used in a shortcut." };
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Win");
  const isFn = /^F\d+$/.test(key);
  if (mods.length === 0 && !isFn) return { error: "Add a modifier (Ctrl, Alt, Shift or Win), or use a function key." };
  if (mods.length === 1 && mods[0] === "Shift" && !isFn) return { error: "Shift alone would block typing. Add Ctrl or Alt." };
  return [...mods, key].join("+");
}

export function prettyShortcut(accel: string): string[] {
  return accel ? accel.split("+") : [];
}
