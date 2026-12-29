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

/** What the user holds together, or null while only modifiers are down. */
export function pressedKeys(e: KeyboardEvent): string | null {
  if (!e.code || isModifier(e.code)) return null;
  return [...MODIFIERS.filter((m) => m.held(e)).map((m) => m.name), e.code].join("+");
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
