// The Undo of "Replace all" (Issue #621) in a long transcript, and after its recording was left.
import { expect, test } from "@playwright/test";
import { E2E_NOW } from "./clock";

test("undo keeps the place in the transcript, and reaches a recording that was opened again", async ({ page }) => {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto("/?series=1");
  const main = page.getByRole("main");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const line = (text: string) => main.locator("li p", { hasText: text });
  const openMeeting = async () => {
    await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
    await main.getByRole("button", { name: "Weekly product sync #1" }).click();
    await main.getByRole("button", { name: "Transcript", exact: true }).click();
  };
  const replaceAll = async () => {
    await button("Find in transcript").click();
    await main.getByRole("textbox", { name: "Find in transcript" }).fill("week 1 notes");
    // The row is closed each time the search opens, so this click opens it.
    await button("Replace").click();
    await main.getByRole("textbox", { name: "Replace with" }).fill("Sprint");
    await button("Replace all").click();
  };

  await openMeeting();
  await replaceAll();
  await line("Sprint, part 40.").scrollIntoViewIfNeeded();
  await button("Undo").click();
  await expect(line("Week 1 notes, part 40.")).toBeInViewport();
  // Longer than a smooth scroll to the first match takes.
  await page.waitForTimeout(800);
  await expect(line("Week 1 notes, part 40.")).toBeInViewport();

  await button("Close").click();
  await replaceAll();
  await openMeeting();
  await expect(line("Sprint, part 1.")).toBeVisible();
  await button("Undo").last().click();
  await expect(line("Week 1 notes, part 1.")).toBeVisible();
});
