// Only the lists scroll, never the window itself: long live captions once pushed the whole app,
// sidebar included, out of view.
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

const LINES = Array.from({ length: 80 }, (_, i) => ({
  id: i * 2 + (i % 3 === 0 ? 1 : 0),
  text: `Sample caption number ${i + 1}`,
  committed: i < 79,
  track: i % 3 === 0 ? "mic" : "system",
  start_ms: i * 1000,
}));

async function expectOnlyListsScroll(page: Page) {
  // How far the window and the main area could scroll.
  const extra = await page.evaluate(() =>
    [document.documentElement, document.getElementById("mj-main")!].map((el) => ({
      width: el.scrollWidth - el.clientWidth,
      height: el.scrollHeight - el.clientHeight,
    })),
  );
  expect(extra).toEqual([
    { width: 0, height: 0 },
    { width: 0, height: 0 },
  ]);
}

async function startMeeting(page: Page) {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto("/?translation=1");
  await page.getByRole("main").getByRole("button", { name: /^Online meeting/ }).click();
}

const showLines = (page: Page) =>
  page.evaluate((lines) => window.__e2e!.emit("meeting://live", { session_id: "s1", lines }), LINES);

test("many live captions scroll in their list, not the window", async ({ page }) => {
  await startMeeting(page);
  await showLines(page);
  await expect(page.getByRole("main").getByText("Sample caption number 80")).toBeInViewport();
  await expectOnlyListsScroll(page);
});

test("many translated captions scroll in their panel, not the window", async ({ page }) => {
  await startMeeting(page);
  await page.locator("main header").getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Show translation" }).click();
  await showLines(page);
  const panel = page.getByRole("complementary", { name: "Translation" });
  await expect(panel.getByText("[translated] Sample caption number 79")).toBeInViewport();
  await expectOnlyListsScroll(page);
});
