// Minutes kept as files in a folder of the user (ADR-0092).
import { expect, test, type Page } from "@playwright/test";

const files = (page: Page) =>
  page.evaluate(() =>
    // Right after the page has loaded, the fake backend may still be on its way.
    (window.__e2e?.calls ?? [])
      .filter((c) => c.cmd === "save_minutes_file")
      .map((c) => c.args as { recordingId: string; content: string; newMinutes: boolean }),
  );
const open = async (page: Page, flags: string) => {
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
};
const make = (page: Page) => page.getByRole("button", { name: "Create minutes" }).click();
const leave = (page: Page) => page.getByRole("navigation").getByRole("button", { name: "History" }).click();

test("new minutes go to the folder with the transcript", async ({ page }) => {
  await open(page, "folder=1");
  await make(page);
  await expect.poll(async () => (await files(page)).length).toBe(1);
  const [file] = await files(page);
  expect(file).toMatchObject({ recordingId: "rec-1", newMinutes: true });
  expect(file.content).toContain('title: "Weekly product sync"');
  expect(file.content).toContain("## Minutes");
  expect(file.content).toContain("## Transcript");
});

test("leaving the page brings the file up to date, but makes none", async ({ page }) => {
  await open(page, "folder=1");
  await make(page);
  await expect.poll(async () => (await files(page)).length).toBe(1);
  await leave(page);
  await expect.poll(async () => (await files(page)).map((f) => f.newMinutes)).toEqual([true, false]);
});

test("without a folder nothing is saved", async ({ page }) => {
  await open(page, "");
  await make(page);
  await expect(page.getByText("Who drafts the notice.").first()).toBeVisible();
  await leave(page);
  await expect(page.getByRole("heading", { name: "History" })).toBeVisible();
  expect(await files(page)).toEqual([]);
});

test("a folder that is gone is said once for each try, and the minutes stay", async ({ page }) => {
  await open(page, "folder=gone");
  await make(page);
  await expect(page.getByText("Couldn't save the minutes to the folder: The folder is missing")).toBeVisible();
  await expect(page.getByText("Who drafts the notice.").first()).toBeVisible();
});

test("the folder is chosen, changed and given up in the settings", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("navigation").getByRole("button", { name: "Settings" }).click();
  await page.getByRole("main").getByRole("button", { name: "Integrations" }).click();
  await page.getByRole("button", { name: "Choose a folder" }).click();
  await expect(page.getByText("/Users/me/Documents/Minutes")).toBeVisible();
  await expect(page.getByText("The files stay when you delete a recording.")).toBeVisible();
  await page.getByRole("button", { name: "Change the folder for minutes" }).click();
  await page.getByRole("button", { name: "Stop saving to the folder" }).click();
  await expect(page.getByRole("button", { name: "Choose a folder" })).toBeVisible();
  await expect(page.getByText("/Users/me/Documents/Minutes")).toHaveCount(0);
});

test("a cancelled dialog changes nothing", async ({ page }) => {
  await page.goto("/?folder=1&nofolder=1");
  await page.getByRole("navigation").getByRole("button", { name: "Settings" }).click();
  await page.getByRole("main").getByRole("button", { name: "Integrations" }).click();
  await page.getByRole("button", { name: "Change the folder for minutes" }).click();
  await expect(page.getByText("/Users/me/Notes")).toBeVisible();
});

test("a file that is owed is written at the next start, without new minutes", async ({ page }) => {
  await page.goto("/?folder=1&owed=1");
  await expect.poll(async () => (await files(page)).map((f) => [f.recordingId, f.newMinutes])).toEqual([["rec-1", false]]);
});

test("the next start says nothing when the folder is still gone", async ({ page }) => {
  await page.goto("/?folder=gone&owed=1");
  await expect.poll(async () => (await files(page)).length).toBe(1);
  await expect(page.getByText("Couldn't save the minutes to the folder")).toHaveCount(0);
});

test("a page that was open when the app quit is looked at again", async ({ page }) => {
  await open(page, "folder=1");
  await expect(page.getByRole("button", { name: "Create minutes" })).toBeVisible();
  await page.goto("/?folder=1&again=1");
  await expect.poll(async () => (await files(page)).map((f) => [f.recordingId, f.newMinutes])).toEqual([["rec-1", false]]);
});
