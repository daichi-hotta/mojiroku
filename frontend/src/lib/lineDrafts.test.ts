import { expect, it } from "vitest";
import { linesReplaced } from "./find";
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

it("keeps the typed text when all lines are replaced, and when that is undone", () => {
  keepLineDraft("a", { idx: 0, before: "old", draft: "typed" });
  linesReplaced("a", [{ idx: 0, before: "old", after: "new" }]);
  expect(lineDraft("a", [{ idx: 0, text: "new" }])?.draft).toBe("typed");
  linesReplaced("a", [{ idx: 0, before: "new", after: "old" }]);
  expect(lineDraft("a", lines)?.draft).toBe("typed");
  // Transcribed again in the meantime: the line is another one.
  linesReplaced("a", [{ idx: 0, before: "transcribed again", after: "new" }]);
  expect(lineDraft("a", [{ idx: 0, text: "new" }])).toBeNull();
  dropLineDraft("a");
});
