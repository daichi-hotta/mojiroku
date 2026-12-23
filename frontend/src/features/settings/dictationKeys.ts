// The keys of dictation: a combination in the notation that Rust registers, or one key alone.

const MODIFIERS = [
  { name: "Control", sign: "⌃", held: (e: KeyboardEvent) => e.ctrlKey },
  { name: "Alt", sign: "⌥", held: (e: KeyboardEvent) => e.altKey },
  { name: "Shift", sign: "⇧", held: (e: KeyboardEvent) => e.shiftKey },
  { name: "Super", sign: "⌘", held: (e: KeyboardEvent) => e.metaKey },
];

/** Keys that Rust can follow without a second one. The browser does not report fn. */
export const HELD_ALONE = ["MetaRight", "AltRight"];

const isModifier = (code: string) => /^(Control|Alt|Shift|Meta)(Left|Right)$/.test(code) || code === "Fn" || code === "CapsLock";

/** What the user holds together, or null while only modifiers are down. */
export function pressedKeys(e: KeyboardEvent): string | null {
  if (!e.code || isModifier(e.code)) return null;
  return [...MODIFIERS.filter((m) => m.held(e)).map((m) => m.name), e.code].join("+");
}

/** "Control+Shift+KeyD" as macOS writes it: ⌃⇧ D. */
export function keysLabel(shortcut: string): string {
  const names = shortcut.split("+");
  const key = (names.pop() ?? "").replace(/^(Key|Digit)(?=.$)/, "");
  const signs = MODIFIERS.filter((m) => names.includes(m.name)).map((m) => m.sign).join("");
  return signs ? `${signs} ${key}` : key;
}
