import { expect, it } from "vitest";
import { dropLineDraft, keepLineDraft, lineDraft } from "./lineDrafts";

const lines = [
  { idx: 0, text: "old" },
  { idx: 1, text: "other" },
];

it("keeps the typed text of a line until it is dropped or the line changes", () => {
  keepLineDraft("a", { idx: 0, before: "old", draft: "new" });
  expect(lineDraft("a", lines)?.draft).toBe("new");
  expect(lineDraft("b", lines)).toBeNull();
  expect(lineDraft("a", [{ idx: 0, text: "transcribed again" }])).toBeNull();
  dropLineDraft("a");
  expect(lineDraft("a", lines)).toBeNull();
});

it("forgets a text that is the saved one again", () => {
  keepLineDraft("a", { idx: 0, before: "old", draft: "new" });
  keepLineDraft("a", { idx: 0, before: "old", draft: "old" });
  expect(lineDraft("a", lines)).toBeNull();
});
