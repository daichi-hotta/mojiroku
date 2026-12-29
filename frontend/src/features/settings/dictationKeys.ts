// The keys of dictation: a combination in the notation that Rust registers, or one key alone.
import { isWindows } from "@/lib/platform";

const MODIFIERS = [
  { name: "Control", sign: "⌃", word: "Ctrl", held: (e: KeyboardEvent) => e.ctrlKey },
  { name: "Alt", sign: "⌥", word: "Alt", held: (e: KeyboardEvent) => e.altKey },
  { name: "Shift", sign: "⇧", word: "Shift", held: (e: KeyboardEvent) => e.shiftKey },
  { name: "Super", sign: "⌘", word: "Win", held: (e: KeyboardEvent) => e.metaKey },
];

/** Keys that Rust can follow without a second one. The browser does not report fn. */
export const HELD_ALONE = isWindows ? ["ControlRight", "AltRight"] : ["MetaRight", "AltRight"];

const isModifier = (code: string) => /^(Control|Alt|Shift|Meta)(Left|Right)$/.test(code) || code === "Fn" || code === "CapsLock";

/** The names of the keys that lie elsewhere on some keyboards, by the number that Windows gives them. */
const MOVED: Record<number, string> = {
  186: "Semicolon", 187: "Equal", 188: "Comma", 189: "Minus", 190: "Period", 191: "Slash", 192: "Backquote",
  219: "BracketLeft", 220: "Backslash", 221: "BracketRight", 222: "Quote",
};

/** Rust registers this number on Windows, and not the place of the key, which `code` names. On a French
 * keyboard the key A lies where `code` says KeyQ. */
function nameOnWindows({ code, keyCode }: KeyboardEvent): string {
  if (keyCode >= 65 && keyCode <= 90) return `Key${String.fromCharCode(keyCode)}`;
  return MOVED[keyCode] ?? code;
}

/** What the user holds together, or null while only modifiers are down. */
export function pressedKeys(e: KeyboardEvent, windows = isWindows): string | null {
  if (!e.code || isModifier(e.code)) return null;
  const key = windows ? nameOnWindows(e) : e.code;
  return [...MODIFIERS.filter((m) => m.held(e)).map((m) => m.name), key].join("+");
}

/** "Control+Shift+KeyD" as macOS writes it: ⌃⇧ D. On Windows: Ctrl+Shift+D. */
export function keysLabel(shortcut: string, windows = isWindows): string {
  const names = shortcut.split("+");
  const key = (names.pop() ?? "").replace(/^(Key|Digit)(?=.$)/, "");
  const modifiers = MODIFIERS.filter((m) => names.includes(m.name));
  if (windows) return [...modifiers.map((m) => m.word), key].join("+");
  const signs = modifiers.map((m) => m.sign).join("");
  return signs ? `${signs} ${key}` : key;
}
