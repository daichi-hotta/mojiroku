import { expect, it } from "vitest";
import { hasUnsavedText, markUnsavedText } from "./unsavedText";

it("holds until every editor is closed", () => {
  expect(hasUnsavedText()).toBe(false);
  const [first, second] = [markUnsavedText(), markUnsavedText()];
  first();
  first();
  expect(hasUnsavedText()).toBe(true);
  second();
  expect(hasUnsavedText()).toBe(false);
});
