// A search result of the history opens at the words searched for (Issue #614).
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

const WORDS = "decided for week 1";

// The words are in line 30 of 40, which is out of view when the recording opens at the top.
async function search(page: Page) {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto("/?series=1");
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("textbox", { name: "Search titles, people, what was said and minutes" }).fill(WORDS);
  await expect(page.getByText("1 match", { exact: true })).toBeVisible();
}

const finder = (page: Page) => page.getByRole("textbox", { name: "Find in transcript" });
const result = (page: Page) => page.getByRole("main").getByRole("button", { name: "Weekly product sync #1" });
const match = (page: Page) => page.getByRole("main").locator("mark", { hasText: WORDS });

test("a click on a result shows the first match, and the query does not come back", async ({ page }) => {
  await search(page);
  // The text of the result, not its title button.
  await page.getByRole("main").getByText("Week 1 notes, part 1.").click();
  await expect(finder(page)).toHaveValue(WORDS);
  await expect(match(page)).toBeInViewport();

  await page.getByRole("main").getByRole("button", { name: "Close" }).click();
  await expect(finder(page)).toHaveCount(0);
  // Leave and return through the history without a query.
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await result(page).click();
  await expect(page.getByRole("heading", { name: "Weekly product sync #1" })).toBeVisible();
  await expect(finder(page)).toHaveCount(0);
});

test("the title button opens a result at the match with the keyboard", async ({ page }) => {
  await search(page);
  await result(page).press("Enter");
  await expect(finder(page)).toHaveValue(WORDS);
  await expect(match(page)).toBeInViewport();
});
