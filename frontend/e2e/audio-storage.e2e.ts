// What the app shows and offers once the audio of a recording is gone, or cannot be read (Issue #626).
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

const start = async (page: Page, flags: string) => {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(`/?${flags}`);
  return page.getByRole("main");
};

test("a deletion that leaves a file still updates the player and the space", async ({ page }) => {
  const main = await start(page, "audio=1&audioleft=1");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Delete only the audio" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete only the audio" }).click();
  await expect(page.getByText("Some audio files could not be deleted")).toBeVisible();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toHaveCount(0);
});

test("a recording stays when a file of its audio cannot be deleted", async ({ page }) => {
  const main = await start(page, "audioleft=1");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Delete", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Some audio files could not be deleted")).toBeVisible();
  await expect(main.getByRole("heading", { name: "Weekly product sync" })).toBeVisible();
});

test("Settings say when the saved audio cannot be read", async ({ page }) => {
  const main = await start(page, "audiounread=1");
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "AI models" }).click();
  await expect(main.getByRole("alert")).toHaveText("The folder with the saved audio could not be read");
});

test("a recording says when its audio cannot be read", async ({ page }) => {
  const main = await start(page, "audiounread=1");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await expect(main.getByRole("alert")).toHaveText("The folder with the saved audio could not be read");
});

test("without audio nothing is offered that needs it", async ({ page }) => {
  const main = await start(page, "noaudio=1");
  await page.getByRole("button", { name: /^Lecture audio/ }).click();
  await expect(main.getByText("This recording's audio file was not kept")).toBeVisible();
  await expect(main.getByRole("button", { name: "Transcribe", exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: /^Interview notes/ }).click();
  await expect(main.getByRole("heading", { name: "Interview notes" })).toBeVisible();
  await expect(main.getByRole("button", { name: "Separate speakers" })).toHaveCount(0);
  await page.getByRole("button", { name: "History", exact: true }).click();
  await main.getByRole("button", { name: "Transcribe", exact: true }).first().click();
  await expect(page.getByText("This recording's audio file was not kept")).toBeVisible();
});

test("a meeting with only its mix left does not offer to detect speakers again", async ({ page }) => {
  for (const [flags, offered] of [["", 1], ["mixleft=1", 0]] as const) {
    const main = await start(page, flags);
    await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
    await main.getByRole("button", { name: "More", exact: true }).click();
    await expect(page.getByRole("menuitem", { name: "Delete only the audio" })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Redetect speakers" })).toHaveCount(offered);
  }
});
