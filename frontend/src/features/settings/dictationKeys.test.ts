import { describe, expect, it } from "vitest";
import { keysLabel, pressedKeys } from "./dictationKeys";

const press = (code: string, held: Partial<KeyboardEvent> = {}) => pressedKeys({ code, ...held } as KeyboardEvent);

describe("dictation keys", () => {
  it("names what is held together", () => {
    expect(press("KeyK", { ctrlKey: true, altKey: true })).toBe("Control+Alt+KeyK");
    expect(press("F6")).toBe("F6");
  });

  it("takes the key that Windows registers, wherever it lies", () => {
    const pressed = (code: string, keyCode: number) =>
      pressedKeys({ code, keyCode, ctrlKey: true, altKey: true } as KeyboardEvent, true);
    // A on a French keyboard, @ on a Japanese one.
    expect(pressed("KeyQ", 65)).toBe("Control+Alt+KeyA");
    expect(pressed("BracketLeft", 192)).toBe("Control+Alt+Backquote");
    expect(pressed("Digit2", 50)).toBe("Control+Alt+Digit2");
    expect(press("KeyQ", { keyCode: 65, ctrlKey: true })).toBe("Control+KeyQ");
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
