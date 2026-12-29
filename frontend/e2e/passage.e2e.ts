// A passage of a recording is taken out: its lines and its sound (ADR-0095).
import { expect, test, type Page } from "@playwright/test";

const start = async (page: Page, flags = "audio=1") => {
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  const main = page.getByRole("main");
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Remove a passage" }).click();
  return main;
};
const pick = (page: Page, text: string) => page.getByRole("button", { name: new RegExp(`^Choose for removal .*${text}`) });
const removals = (page: Page) => page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "remove_passage").map((c) => c.args));

test("the lines between two clicks go after a question", async ({ page }) => {
  const main = await start(page);
  const remove = main.getByRole("button", { name: "Remove passage" });
  await expect(remove).toBeDisabled();
  await pick(page, "Then we ship").click();
  await expect(main.getByText("(1 line)")).toBeVisible();
  await pick(page, "QA can run").click();
  await expect(main.getByText("(2 lines)")).toBeVisible();
  await expect(pick(page, "QA can run")).toHaveAttribute("aria-pressed", "true");
  await expect(pick(page, "Let's start")).toHaveAttribute("aria-pressed", "false");
  await remove.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Remove 2 lines and their audio?")).toBeVisible();
  await expect(dialog.getByText("The minutes stay as they are")).toBeVisible();
  expect(await removals(page)).toEqual([]);
  const before = await page.locator("audio").getAttribute("src");
  await dialog.getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("Removed 2 lines and their audio.")).toBeVisible();
  expect(await removals(page)).toEqual([{ recordingId: "rec-1", startMs: 4200, endMs: 1_980_000, lines: 2 }]);
  await expect(main.locator("li p", { hasText: "QA can run" })).toHaveCount(0);
  await expect(main.locator("li p", { hasText: "Let's start" })).toBeVisible();
  await expect(remove).toHaveCount(0);
  // The player does not go on with the sound it has.
  await expect(page.locator("audio")).not.toHaveAttribute("src", before!);
});

test("a third click begins anew, and the times still play", async ({ page }) => {
  const main = await start(page);
  await pick(page, "Let's start").click();
  await pick(page, "Then we ship").click();
  await expect(main.getByText("(3 lines)")).toBeVisible();
  await pick(page, "QA can run").click();
  await expect(main.getByText("(1 line)")).toBeVisible();
  await main.getByRole("button", { name: /^Play from here/ }).first().click();
  await expect(main.getByText("(1 line)")).toBeVisible();
});

test("Escape closes the question, then the choosing", async ({ page }) => {
  const main = await start(page);
  await pick(page, "QA can run").click();
  await main.getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(main.getByText("(1 line)")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(main.getByRole("button", { name: "Remove passage" })).toHaveCount(0);
  await expect(pick(page, "QA can run")).toHaveCount(0);
  expect(await removals(page)).toEqual([]);
});

test("a failure says so and the lines stay", async ({ page }) => {
  const main = await start(page, "audio=1&cutfail=1");
  await pick(page, "QA can run").click();
  await main.getByRole("button", { name: "Remove passage" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("The audio could not be silenced")).toBeVisible();
  await expect(main.locator("li p", { hasText: "QA can run" })).toBeVisible();
});

test("the file in the folder for minutes loses the lines at once", async ({ page }) => {
  const main = await start(page, "audio=1&folder=1&minutes=2");
  await pick(page, "QA can run").click();
  await main.getByRole("button", { name: "Remove passage" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("Removed 1 line and its audio.")).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => window.__e2e!.calls.some((c) => c.cmd === "owe_minutes_file" && (c.args as { recordingId: string }).recordingId === "rec-1")))
    .toBe(true);
});

test("an imported FLAC file can be cut, another format not", async ({ page }) => {
  await start(page, "audio=1&importedflac=1");
  await expect(pick(page, "QA can run")).toBeVisible();
  await page.goto("/?audio=1&importedmp3=1");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await page.getByRole("main").getByRole("button", { name: "More", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "Remove a passage" })).toBeDisabled();
});
