// Choosing several recordings in the history and deleting them in one go (Issue #637).
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

async function choose(page: Page, url = "/") {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(url);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("main").getByRole("button", { name: "Select", exact: true }).click();
  return page.getByRole("main");
}
const deleted = (page: Page) =>
  page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "delete_recording").map((c) => (c.args as { id: string }).id));

test("a recording that a search hides is no longer chosen, and a reload keeps the choice", async ({ page }) => {
  const main = await choose(page);
  await main.getByRole("button", { name: "Select all" }).click();
  const loads = () => page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "list_recording_rows").length);
  const before = await loads();
  await page.evaluate(() => window.__e2e!.emit("job://update", { job_id: "j", recording_id: "rec-3", kind: "transcribe", status: "completed" }));
  await expect.poll(loads).toBeGreaterThan(before);
  await expect(main.getByText("3 selected")).toBeVisible();

  await main.getByRole("textbox").fill("Interview");
  await expect(main.getByText("1 selected")).toBeVisible();
  await main.getByRole("textbox").fill("");
  await expect(main.getByRole("checkbox")).toHaveCount(3);
  await main.getByRole("button", { name: "Delete", exact: true }).click();
  // One recording: the same question as from its card.
  await expect(page.getByRole("dialog")).toContainText("“Interview notes”");
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await expect(main.getByRole("checkbox")).toHaveCount(2);
  expect(await deleted(page)).toEqual(["rec-2"]);
});

test("one that cannot be deleted stays chosen, and the others are deleted once", async ({ page }) => {
  const main = await choose(page, "/?keeps=1");
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("Delete 3 recordings?");
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  // The fake backend holds the first one: the bar is busy, and nothing else starts.
  await expect(main.locator("[aria-busy=true]").getByRole("button", { name: "Delete" })).toBeDisabled();
  await expect(page.getByRole("dialog").getByRole("button", { name: "Delete" })).toBeDisabled();
  expect(await deleted(page)).toEqual(["rec-1"]);
  await page.evaluate(() => window.__e2e!.emit("e2e://release-delete", null));

  await expect(page.getByText("1 recording could not be deleted. First reason: Some audio files")).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(main.getByRole("checkbox")).toHaveCount(1);
  await expect(main.getByRole("checkbox", { name: "Interview notes" })).toBeChecked();
  expect(await deleted(page)).toEqual(["rec-1", "rec-2", "rec-3"]);
});

test("the keyboard ticks a card, and Escape closes the question before it leaves the mode", async ({ page }) => {
  const main = await choose(page);
  const box = main.getByRole("checkbox", { name: "Weekly product sync" });
  await box.press("Space");
  await main.getByRole("button", { name: "Delete", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(main.getByRole("button", { name: "Delete", exact: true })).toBeFocused();
  await expect(box).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(box).toHaveCount(0);
});

test("the keyboard cannot change the choice behind the question", async ({ page }) => {
  const main = await choose(page);
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Delete", exact: true }).press("Enter");
  const dialog = page.getByRole("dialog", { name: "Delete 3 recordings?" });
  await expect(dialog).toBeFocused();
  // Go through everything that Tab reaches: it is only the dialog.
  for (let i = 0; i < 30; i++) {
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => !!document.activeElement?.closest("#mj-app"))).toBe(false);
  }
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(dialog).toHaveCount(0);
  expect(await deleted(page)).toEqual(["rec-1", "rec-2", "rec-3"]);
});

const started = (page: Page) =>
  page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "transcribe_recording").map((c) => (c.args as { recordingId: string }).recordingId));
// The dialog of a deletion covers the sidebar, but the menu bar can still open another view.
const reopen = async (page: Page) => {
  for (const name of ["Settings", "History"]) {
    await page.getByRole("navigation").getByRole("button", { name }).dispatchEvent("click");
    await expect(page.getByRole("main").getByRole("heading", { name: "History" })).toHaveCount(name === "History" ? 1 : 0);
  }
};

test("a history opened again during a deletion loses the deleted recordings at its end", async ({ page }) => {
  const main = await choose(page, "/?keeps=1");
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await expect.poll(() => deleted(page)).toEqual(["rec-1"]);
  await reopen(page);
  // The first load is over, so only the end of the deletion can remove them.
  await expect(main.getByText("3 items")).toBeVisible();
  // Meanwhile nothing else is started or deleted from here.
  await main.getByRole("button", { name: "More" }).first().click();
  await expect(page.getByRole("menuitem", { name: "Delete" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(main.locator(".group").getByRole("button", { name: "Transcribe" })).toBeDisabled();
  await page.evaluate(() => window.__e2e!.emit("e2e://release-delete", null));
  await expect(main.getByText("1 item", { exact: true })).toBeVisible();
  await expect(main.getByRole("button", { name: "Interview notes" })).toBeVisible();
});

test("a chosen recording without its audio is left out, and the other is started once", async ({ page }) => {
  const main = await choose(page, "/?noaudio=1&waiting=1");
  await main.getByRole("checkbox", { name: "Weekly product sync" }).check();
  await main.getByRole("checkbox", { name: "Lecture audio" }).check();
  const start = main.getByRole("button", { name: "Transcribe", exact: true });
  await start.dblclick();
  // The fake backend holds the start: the bar is busy, and Escape does not leave the mode.
  await expect(main.locator("[aria-busy=true]")).toBeVisible();
  await expect(start).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(main.getByText("2 selected")).toBeVisible();
  await page.evaluate(() => window.__e2e!.emit("e2e://release-start", null));

  await expect(page.getByText("Transcription started for 1 recording. 1 left out. First reason: This recording's audio")).toBeVisible();
  await expect(main.getByText("0 selected")).toBeVisible();
  await expect(main.locator("[aria-busy=true]")).toHaveCount(0);
  expect(await started(page)).toEqual(["rec-1"]);
});

test("a history opened again during a start is busy until its end", async ({ page }) => {
  const main = await choose(page, "/?waiting=1");
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Transcribe", exact: true }).click();
  await expect.poll(() => started(page)).toEqual(["rec-1"]);
  await reopen(page);
  await main.getByRole("button", { name: "Select", exact: true }).click();
  await expect(main.locator("[aria-busy=true]")).toBeVisible();
  await page.evaluate(() => window.__e2e!.emit("e2e://release-start", null));
  await expect(main.getByText("Processing")).toHaveCount(2);
  await expect(main.locator("[aria-busy=true]")).toHaveCount(0);
  expect(await started(page)).toEqual(["rec-1", "rec-3"]);
});

test("a chosen recording that was started elsewhere meanwhile is not started again", async ({ page }) => {
  const main = await choose(page, "/?waiting=1");
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Transcribe", exact: true }).click();
  await expect.poll(() => started(page)).toEqual(["rec-1"]);
  await reopen(page);
  await main.getByRole("button", { name: "Lecture audio" }).click();
  await main.getByRole("button", { name: "Transcribe", exact: true }).click();
  await expect.poll(() => started(page)).toEqual(["rec-1", "rec-3"]);
  await page.evaluate(() => window.__e2e!.emit("e2e://release-start", null));
  await expect(page.getByText("Transcription started for 1 recording. 2 left out.")).toBeVisible();
  expect(await started(page)).toEqual(["rec-1", "rec-3"]);
});

test("a history opened again while one card starts does not start it a second time", async ({ page }) => {
  await page.goto("/?waiting=1");
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  const main = page.getByRole("main");
  const start = main.locator(".group", { hasText: "Weekly product sync" }).getByRole("button", { name: "Transcribe" });
  await start.click();
  await expect.poll(() => started(page)).toEqual(["rec-1"]);
  await reopen(page);
  await expect(start).toBeDisabled();
  await page.evaluate(() => window.__e2e!.emit("e2e://release-start", null));
  await expect(main.getByText("Processing")).toHaveCount(1);
  expect(await started(page)).toEqual(["rec-1"]);
});
