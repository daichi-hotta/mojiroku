import { describe, expect, it } from "vitest";
import { keepReloadOutOfTheMenu, TEXT_FIELD } from "./platform";

describe("keepReloadOutOfTheMenu", () => {
  const isBlocked = (selected: string, inTextField = false) => {
    let blocked = false;
    const target = { closest: (selector: string) => (selector === TEXT_FIELD && inTextField ? {} : null) };
    keepReloadOutOfTheMenu({
      addEventListener: (_: string, listener: (event: unknown) => void) =>
        listener({ target, preventDefault: () => (blocked = true) }),
      getSelection: () => ({ toString: () => selected }),
    } as unknown as Window);
    return blocked;
  };

  it("blocks the menu of the page, but not those of text", () => {
    expect(isBlocked("")).toBe(true);
    expect(isBlocked("a line")).toBe(false);
    expect(isBlocked("", true)).toBe(false);
  });

  it("does not take a slider, checkbox or radio button for a text field", () => {
    for (const type of ["range", "checkbox", "radio"]) expect(TEXT_FIELD).toContain(`[type=${type}]`);
  });
});
