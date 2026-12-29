// Backups of the history, and recordings brought back from one (ADR-0094).
import { expect, test, type Page } from "@playwright/test";

const settings = async (page: Page, flags: string) => {
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "AI models" }).click();
  return page.getByRole("main");
};
const calls = (page: Page, cmd: string) => page.evaluate((cmd) => window.__e2e!.calls.filter((c) => c.cmd === cmd).map((c) => c.args), cmd);
const make = async (page: Page) => {
  await page.getByRole("button", { name: "Back up" }).click();
  await page.getByRole("button", { name: "Choose a place" }).click();
};

test("a backup without audio", async ({ page }) => {
  const main = await settings(page, "");
  await main.getByRole("button", { name: "Back up" }).click();
  await expect(main.getByText("Include the audio (1.4 GB)")).toBeVisible();
  await main.getByRole("switch", { name: "Include the audio" }).click();
  await main.getByRole("button", { name: "Choose a place" }).click();
  await expect(page.getByText('The backup is in the folder "mojiroku 2026-12-30".')).toBeVisible();
  expect(await calls(page, "make_backup")).toEqual([{ audio: false }]);
});

test("a cancelled dialog says nothing", async ({ page }) => {
  const main = await settings(page, "nofolder=1");
  await make(page);
  await expect(main.getByRole("button", { name: "Back up" })).toBeVisible();
  await main.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByText("The backup is in")).toHaveCount(0);
});

test("a long copy goes on when the settings are left, and can be stopped", async ({ page }) => {
  const main = await settings(page, "slowbackup=1");
  await make(page);
  await expect(main.getByText("Copying 25%")).toBeVisible();
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "AI models" }).click();
  await expect(main.getByText("Copying 25%")).toBeVisible();
  await main.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByText("Stopped. Nothing was copied.")).toBeVisible();
  await expect(main.getByRole("button", { name: "Back up" })).toBeVisible();
  await make(page);
  await expect(main.getByText("Copying 25%")).toBeVisible();
  await page.evaluate(() => window.__e2e!.emit("e2e://backup-copied", null));
  await expect(page.getByText('The backup is in the folder "mojiroku 2026-12-30".')).toBeVisible();
});

test("recordings that are not here come back after a question", async ({ page }) => {
  const main = await settings(page, "backup=2");
  const bring = main.getByRole("button", { name: "Restore" });
  await bring.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Restore 2 recordings?")).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  expect(await calls(page, "restore_backup")).toHaveLength(0);
  expect(await calls(page, "close_backup")).toHaveLength(1);
  await bring.click();
  await dialog.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("Restored 2 recordings.")).toBeVisible();
  await expect(main.getByText("Recording audio 1.6 GB")).toBeVisible();
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await expect(main.getByText("Brought back 1", { exact: true })).toBeVisible();
});

test("a backup without audio says so before the question", async ({ page }) => {
  for (const [silent, text] of [
    ["2", "This backup has no audio for them."],
    ["1", "1 of them have no audio in the backup."],
  ]) {
    const main = await settings(page, `backup=2&silent=${silent}`);
    await main.getByRole("button", { name: "Restore" }).click();
    await expect(page.getByRole("dialog").getByText(text)).toBeVisible();
  }
});

test("a backup that is read when the settings are left asks on return", async ({ page }) => {
  const main = await settings(page, "backup=2&slowopen=1");
  await main.getByRole("button", { name: "Restore" }).click();
  await expect(main.getByText("Preparing…")).toBeVisible();
  await expect(main.getByRole("button", { name: "Back up" })).toHaveCount(0);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.evaluate(() => window.__e2e!.emit("e2e://backup-read", null));
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByRole("dialog").getByText("Restore 2 recordings?")).toBeVisible();
});

test("a history opened during the return shows what came back", async ({ page }) => {
  const main = await settings(page, "backup=2&slowbackup=1");
  await main.getByRole("button", { name: "Restore" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Restore" }).click();
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await expect(main.getByText("Weekly product sync").first()).toBeVisible();
  await expect(main.getByText("Brought back 1", { exact: true })).toHaveCount(0);
  await page.evaluate(() => window.__e2e!.emit("e2e://backup-copied", null));
  await expect(main.getByText("Brought back 1", { exact: true })).toBeVisible();
});

test("a backup with nothing new and another folder are said", async ({ page }) => {
  await settings(page, "backup=0");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("Every recording in this backup is already in the app.")).toBeVisible();
  await settings(page, "backup=no");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("This is no backup.")).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});
