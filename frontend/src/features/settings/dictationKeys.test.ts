import { describe, expect, it } from "vitest";
import { keysLabel, pressedKeys } from "./dictationKeys";

const press = (code: string, held: Partial<KeyboardEvent> = {}) => pressedKeys({ code, ...held } as KeyboardEvent);

describe("dictation keys", () => {
  it("names what is held together", () => {
    expect(press("KeyK", { ctrlKey: true, altKey: true })).toBe("Control+Alt+KeyK");
    expect(press("F6")).toBe("F6");
  });

  it("waits while only modifiers are down", () => {
    expect(press("MetaRight", { metaKey: true })).toBeNull();
    expect(press("ShiftLeft", { shiftKey: true, ctrlKey: true })).toBeNull();
  });

  it("writes them as macOS does", () => {
    expect(keysLabel("Control+Shift+Space")).toBe("⌃⇧ Space");
    expect(keysLabel("Super+Alt+Digit2")).toBe("⌥⌘ 2");
    expect(keysLabel("F6")).toBe("F6");
  });

  it("writes them as Windows does", () => {
    expect(keysLabel("Control+Shift+Space", true)).toBe("Ctrl+Shift+Space");
    expect(keysLabel("Super+Alt+Digit2", true)).toBe("Alt+Win+2");
    expect(keysLabel("F6", true)).toBe("F6");
  });
});
