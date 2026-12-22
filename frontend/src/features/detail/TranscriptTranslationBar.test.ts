import { describe, expect, it, vi } from "vitest";
import { dicts } from "@/i18n";
import { memoryAnswer, missingLines, runningPercent } from "@/lib/transcriptTranslation";
import { translateMenuItems } from "./TranscriptTranslationBar";

describe("translate menu (#390)", () => {
  for (const lang of ["ja", "en"] as const) {
    const copy = dicts[lang].detail.transcriptTranslation;
    it(`is a choice of one, and the current choice only closes the menu (${lang})`, () => {
      const choose = vi.fn();
      const items = translateMenuItems(copy, { supported: true, target: "ja", choose }, "en");
      expect(items.map((i) => [i.label, i.selected])).toEqual([[copy.intoJapanese, true], [copy.intoEnglish, false], [copy.original, false]]);
      items[0].onSelect();
      expect(choose).not.toHaveBeenCalled();
      items[1].onSelect();
      items[2].onSelect();
      expect(choose.mock.calls).toEqual([["en"], [null]]);
    });
  }

  it("gives the reason only after a clear no", () => {
    const copy = dicts.en.detail.transcriptTranslation;
    const menu = (supported: boolean | null) => translateMenuItems(copy, { supported, target: null, choose: () => {} }, "ja");
    const languages = (supported: boolean | null) => menu(supported).filter((i) => i.selected !== undefined && i.label !== copy.original);
    expect(languages(null).every((i) => i.disabled)).toBe(true);
    expect(menu(null).some((i) => i.label === copy.unavailable)).toBe(false);
    expect(languages(false).every((i) => i.disabled)).toBe(true);
    expect(menu(false).some((i) => i.label === copy.unavailable)).toBe(true);
    expect(languages(true).some((i) => i.disabled)).toBe(false);
    expect(menu(true).some((i) => i.label === copy.unavailable)).toBe(false);
  });

  it("lets the languages be chosen when the memory check fails", async () => {
    await expect(memoryAnswer(Promise.reject(new Error("no answer")))).resolves.toBe(true);
    await expect(memoryAnswer(Promise.resolve(false))).resolves.toBe(false);
  });

  it("counts every line on the screen, also a repeated one", () => {
    const texts = [...Array.from({ length: 5 }, () => "はい"), ...Array.from({ length: 15 }, (_, i) => `line ${i}`)];
    expect(missingLines(new Map(), texts)).toBe(20);
    expect(missingLines(new Map([["はい", "Yes"], ["line 0", "Line 0"]]), texts)).toBe(14);
    expect(missingLines(new Map(), ["", "  ", "x".repeat(4097)])).toBe(0);
    expect(dicts.en.detail.transcriptTranslation.incomplete(20)).toBe("20 lines have no translation.");
  });

  it("shows a percentage while it runs", () => {
    expect(runningPercent(4, 16)).toBe(25);
    expect(runningPercent(0, null)).toBeNull();
    expect(dicts.ja.detail.transcriptTranslation.running(25)).toBe("翻訳しています… 25%");
    expect(dicts.en.detail.transcriptTranslation.running(null)).toBe("Translating…");
  });
});
