import { describe, expect, it } from "vitest";
import en from "./en";
import ja from "./ja";
import { forWindows, WORDS } from "./windows";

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

  it("name the keys of a PC", () => {
    for (const dict of [ja, en]) {
      const { settings, errors } = forWindows(dict);
      for (const text of [settings.dictation.pressKeys, errors["error.dictation.keys"]]) {
        expect(text).toMatch(/Ctrl.*Alt.*Shift.*F1/);
        expect(text).not.toMatch(/[⌃⌥⇧⌘]/);
      }
      expect(settings.dictation.needsMicrophone).toContain("Windows");
    }
  });

  it("keep what the user wrote", () => {
    const windows = forWindows(ja);
    expect(windows.settings.models.templates.copyName("Mac 移行")).toBe("Mac 移行のコピー");
    expect(windows.output.aiPromptHead("Mac 移行会議")).toContain("Mac 移行会議");
  });

  it("have no rule for a text that is gone", () => {
    const texts: string[] = [];
    const collect = (value: unknown) => {
      if (typeof value === "string") texts.push(value);
      else if (value && typeof value === "object") Object.values(value).forEach(collect);
    };
    [ja, en].forEach(collect);
    for (const [mac] of WORDS) expect(texts.some((text) => text.search(mac) >= 0), String(mac)).toBe(true);
  });

  it("leave the dictionary of the Mac alone", () => {
    forWindows(ja);
    expect(ja.format.sourceKind.system).toContain("Mac");
  });
});
