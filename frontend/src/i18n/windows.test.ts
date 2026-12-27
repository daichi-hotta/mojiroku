import { describe, expect, it } from "vitest";
import en from "./en";
import ja from "./ja";
import { forWindows } from "./windows";

describe("texts on Windows", () => {
  it("name the PC, also in lists and in texts with a value", () => {
    for (const dict of [ja, en]) {
      const windows = forWindows(dict);
      expect(windows.settings.models.exceedsTier).toContain("PC");
      expect(windows.format.sourceKind.system).toMatch(/^PC/);
      expect(windows.digest.note(3)).toContain("3");
      expect(windows.digest.note(3)).not.toContain("Mac");
    }
  });

  it("leave the dictionary of the Mac alone", () => {
    forWindows(ja);
    expect(ja.format.sourceKind.system).toContain("Mac");
  });
});
