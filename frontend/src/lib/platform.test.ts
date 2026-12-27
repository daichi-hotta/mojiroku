import { describe, expect, it } from "vitest";
import { keepReloadOutOfTheMenu } from "./platform";

describe("keepReloadOutOfTheMenu", () => {
  const isBlocked = (selected: string) => {
    let blocked = false;
    keepReloadOutOfTheMenu({
      addEventListener: (_: string, listener: (event: unknown) => void) =>
        listener({ target: null, preventDefault: () => (blocked = true) }),
      getSelection: () => ({ toString: () => selected }),
    } as unknown as Window);
    return blocked;
  };

  it("blocks the menu of the page, but not the one that copies selected text", () => {
    expect(isBlocked("")).toBe(true);
    expect(isBlocked("a line")).toBe(false);
  });
});
