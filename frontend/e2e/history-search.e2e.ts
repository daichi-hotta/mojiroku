// A search result of the history opens at the words searched for (Issue #614).
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

const WORDS = "decided for week 1";

// The words are in line 30 of 40, which is out of view when the recording opens at the top.
async function search(page: Page, url = "/?series=1") {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(url);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("textbox", { name: "Search titles, people, what was said, minutes and notes" }).fill(WORDS);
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

test("playback from the start stays at the match", async ({ page }) => {
  await search(page, "/?series=1&audio=1");
  await result(page).click();
  await expect(match(page)).toBeInViewport();
  await page.getByRole("button", { name: "Play", exact: true }).click();
  await expect.poll(() => page.evaluate(() => document.querySelector("audio")?.currentTime ?? 0)).toBeGreaterThan(1);
  await expect(match(page)).toBeInViewport();
  // The button brings the following back.
  await page.getByRole("button", { name: "Back to playback" }).click();
  await expect(match(page)).not.toBeInViewport();
});

test("a result opens at the words it was found by, not at newer ones in the field", async ({ page }) => {
  await search(page);
  await page.getByRole("textbox", { name: "Search titles, people, what was said, minutes and notes" }).fill("unsearchable");
  await expect(page.getByText("database disk image is malformed")).toBeVisible();
  await result(page).click();
  await expect(finder(page)).toHaveValue(WORDS);
  await expect(match(page)).toBeInViewport();
});
