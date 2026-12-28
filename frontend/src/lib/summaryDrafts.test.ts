import { describe, expect, it } from "vitest";
import { dropSummaryDraft, keepSummaryDraft, summaryDraft } from "./summaryDrafts";

describe("summary drafts (#591)", () => {
  it("keeps the typed text of each recording until it is dropped", () => {
    const a = { templateId: "minutes", before: "old", draft: "new" };
    keepSummaryDraft("a", a);
    keepSummaryDraft("b", { ...a, draft: "other" });
    expect(summaryDraft("a")).toEqual(a);
    dropSummaryDraft("a");
    expect(summaryDraft("a")).toBeNull();
    expect(summaryDraft("b")?.draft).toBe("other");
  });

  it("forgets a text that is the saved one again", () => {
    keepSummaryDraft("c", { templateId: "minutes", before: "old", draft: "new" });
    keepSummaryDraft("c", { templateId: "minutes", before: "old", draft: "old" });
    expect(summaryDraft("c")).toBeNull();
  });
});
