import { describe, expect, it } from "vitest";
import { dicts } from "@/i18n";
import { shouldAutoStart, templateLabelFor } from "./TemplateModal";

// 生成を「開いただけで」始めてよいのはローカルで新規作成のときだけ（#107）。
// クラウドは文字起こしを外部へ送るので、必ず利用者が送信ボタンを押す。
describe("shouldAutoStart", () => {
  it("starts local generation of a new summary at once", () => {
    expect(shouldAutoStart("local", false)).toBe(true);
  });
  it("never starts cloud generation by itself", () => {
    expect(shouldAutoStart("cloud", false)).toBe(false);
    expect(shouldAutoStart("cloud", true)).toBe(false);
  });
  it("waits while the engine is unknown", () => {
    expect(shouldAutoStart(null, false)).toBe(false);
  });
  it("asks before replacing an existing summary", () => {
    expect(shouldAutoStart("local", true)).toBe(false);
  });
});

// 自分のテンプレートは「議事録」ではなく、その名前で送信を確かめる（Issue #324）。
describe("templateLabelFor", () => {
  const copy = dicts.en.detail.templateModal.templates;
  it("names a custom template", () => {
    expect(templateLabelFor("tpl-1", copy, "1:1 notes").title).toBe("1:1 notes");
  });
  it("keeps the capitals of a custom name in English", () => {
    const tm = dicts.en.detail.templateModal;
    expect(tm.titleFor("OKR Review", true)).toBe("Create OKR Review");
    expect(tm.replaceNote("OKR Review", true)).toBe("This replaces the current OKR Review.");
    expect(tm.titleFor(copy.minutes.title)).toBe("Create minutes");
  });
  it("keeps the built-in names", () => {
    expect(templateLabelFor("summary", copy).title).toBe(copy.summary.title);
    expect(templateLabelFor("minutes", copy).title).toBe(copy.minutes.title);
  });
});
