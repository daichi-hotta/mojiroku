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
    ["2", "This backup has no audio for the recordings."],
    ["1", "1 of the recordings have no audio in the backup."],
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

test("terms and templates come back, and the next term does not push them out", async ({ page }) => {
  const main = await settings(page, "backup=0&words=1");
  await main.getByRole("button", { name: "Restore" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Restore 2 terms and 1 summary template?")).toBeVisible();
  await dialog.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("Restored 2 terms and 1 summary template.")).toBeVisible();
  await expect(main.getByText("Weekly notes")).toBeVisible();
  const terms = main.getByRole("list", { name: "Terms" });
  await expect(terms.getByRole("listitem")).toHaveCount(3);
  await main.getByRole("textbox", { name: "New term" }).fill("Aoi");
  await page.keyboard.press("Enter");
  await expect(terms.getByRole("listitem")).toHaveCount(4);
  expect((await calls(page, "change_terms")).pop()).toMatchObject({ after: ["Mojiroku", "Kanade", "Tsumugi", "Aoi"] });
});

test("a backup with nothing new and another folder are said", async ({ page }) => {
  await settings(page, "backup=0");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("Everything in this backup is already in the app.")).toBeVisible();
  await settings(page, "backup=no");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("This is no backup.")).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("terms and templates without room, damaged or not saved are said", async ({ page }) => {
  await settings(page, "backup=0&words=full");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("No room is left for 2 terms and 1 summary template.")).toBeVisible();
  await expect(page.getByText("Everything in this backup")).toHaveCount(0);
  await settings(page, "backup=0&words=damaged");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("The terms and summary templates in the backup cannot be read")).toBeVisible();
  await settings(page, "backup=0&words=unread");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("All recordings in this backup are already in the app. Not everything can be restored. The saved templates could not be read.")).toBeVisible();
  await settings(page, "backup=0&words=incomplete");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByText("Some terms or summary templates could not be read when this backup was made")).toBeVisible();
  // In the question too, when something else comes back.
  await settings(page, "backup=2&words=full");
  await page.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByRole("dialog").getByText("No room is left for 2 terms")).toBeVisible();
  const main = await settings(page, "backup=2&words=fail");
  await page.getByRole("button", { name: "Restore" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Restore" }).click();
  // What came back is counted after the return, not before it.
  await expect(page.getByText("Restored 2 recordings and 2 terms. Not everything can be restored. The change to your templates could not be saved")).toBeVisible();
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await expect(main.getByText("Brought back 1", { exact: true })).toBeVisible();
});

test("a backup without the templates says so", async ({ page }) => {
  await settings(page, "notemplates=1");
  await make(page);
  await expect(page.getByText("Not everything is in it. The saved templates could not be read.")).toBeVisible();
});

test("a term that is saved before the list knows the terms from a backup does not push them out", async ({ page }) => {
  const main = await settings(page, "backup=0&words=1");
  const terms = main.getByRole("list", { name: "Terms" });
  await expect(terms.getByRole("listitem")).toHaveCount(1);
  // As if they came between the last look at the settings and the save.
  await page.evaluate(() => (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string) => Promise<unknown> } }).__TAURI_INTERNALS__.invoke("restore_backup"));
  await main.getByRole("textbox", { name: "New term" }).fill("Aoi");
  await page.keyboard.press("Enter");
  await expect(terms.getByRole("listitem")).toHaveCount(4);
  await expect(terms.getByRole("textbox").nth(3)).toHaveValue("Aoi");
});

test("a term that is being edited stays when something comes back", async ({ page }) => {
  const main = await settings(page, "backup=1&words=1&slowbackup=1");
  await main.getByRole("button", { name: "Restore" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Restore" }).click();
  const term = main.getByRole("list", { name: "Terms" }).getByRole("textbox").first();
  await term.fill("Mojiroku 2");
  await page.evaluate(() => window.__e2e!.emit("e2e://backup-copied", null));
  await expect(main.getByRole("list", { name: "Terms" }).getByRole("listitem")).toHaveCount(3);
  await expect(term).toHaveValue("Mojiroku 2");
  await expect(term).toBeFocused();
});

test("the terms stay on the screen when a change is refused because the settings cannot be read", async ({ page }) => {
  const main = await settings(page, "termsunread=1");
  const terms = main.getByRole("list", { name: "Terms" });
  await main.getByRole("textbox", { name: "New term" }).fill("Aoi");
  await page.keyboard.press("Enter");
  await expect(main.getByText("The settings could not be read.")).toBeVisible();
  await expect(terms.getByRole("textbox")).toHaveCount(1);
  await expect(terms.getByRole("textbox")).toHaveValue("Mojiroku");
});

const replaceSettings = (page: Page) =>
  page.evaluate(async () => {
    const invoke = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__.invoke;
    await invoke("set_settings", { settings: await invoke("get_settings") });
  });

test("terms that stayed on the screen are saved once the settings can be read again", async ({ page }) => {
  const main = await settings(page, "termsunread=1");
  const terms = main.getByRole("list", { name: "Terms" }).getByRole("textbox");
  const add = async (term: string) => {
    await main.getByRole("textbox", { name: "New term" }).fill(term);
    await page.keyboard.press("Enter");
  };
  await add("Aoi");
  await expect(main.getByText("The settings could not be read.")).toBeVisible();
  // Another setting replaces the damaged file. The new one has no terms.
  await replaceSettings(page);
  await add("Aoi");
  await expect(terms).toHaveCount(2);
  await expect(terms.nth(0)).toHaveValue("Mojiroku");
  await expect(terms.nth(1)).toHaveValue("Aoi");
  await expect(main.getByText("The settings could not be read.")).toHaveCount(0);
});

test("two refused changes at the same time leave the saved terms on the screen", async ({ page }) => {
  const main = await settings(page, "termsunread=slow");
  const terms = main.getByRole("list", { name: "Terms" }).getByRole("textbox");
  const add = main.getByRole("textbox", { name: "New term" });
  await main.getByRole("button", { name: "Delete Mojiroku" }).click();
  await expect(terms).toHaveCount(0);
  await add.fill("Aoi");
  await page.keyboard.press("Enter");
  await expect.poll(() => page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "change_terms").length)).toBe(2);
  await page.waitForTimeout(600);
  await expect(terms).toHaveCount(1);
  await expect(terms).toHaveValue("Mojiroku");

  // Once the settings can be read again, two quick changes both count.
  await replaceSettings(page);
  await add.fill("Aoi");
  await page.keyboard.press("Enter");
  await expect(terms).toHaveCount(2);
  await main.getByRole("button", { name: "Delete Mojiroku" }).click();
  await expect.poll(() => page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "change_terms").length)).toBe(4);
  await page.waitForTimeout(600);
  await expect(terms).toHaveCount(1);
  await expect(terms).toHaveValue("Aoi");
});

test("a change that is saved right after a refused one leaves its own rows and no error", async ({ page }) => {
  const main = await settings(page, "termsunread=slow");
  const terms = main.getByRole("list", { name: "Terms" }).getByRole("textbox");
  await main.getByRole("textbox", { name: "New term" }).fill("Aoi");
  await page.keyboard.press("Enter");
  await main.getByRole("button", { name: "Delete Mojiroku" }).click();
  // The first change is refused, and the settings are replaced before the second one is answered.
  // In the page, because the second answer comes 400 ms after the first.
  await page.waitForFunction(() => document.body.innerText.includes("The settings could not be read."), null, { polling: "raf" });
  await replaceSettings(page);
  await expect(terms).toHaveCount(1);
  await expect(terms).toHaveValue("Aoi");
  await expect(main.getByText("The settings could not be read.")).toHaveCount(0);
});

for (const n of [99, 100])
  test(`terms that no file has are saved with ${n} of a backup, or named when there is no room`, async ({ page }) => {
    const main = await settings(page, `termsunread=1&backup=0&terms=${n}`);
    const terms = main.getByRole("list", { name: "Terms" }).getByRole("textbox");
    const add = async (term: string) => {
      await main.getByRole("textbox", { name: "New term" }).fill(term);
      await page.keyboard.press("Enter");
    };
    await add("Aoi");
    await expect(main.getByText("The settings could not be read.")).toBeVisible();
    await replaceSettings(page);
    await main.getByRole("button", { name: "Restore" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Restore" }).click();
    await expect(terms).toHaveCount(100);
    await expect(main.getByText("The settings could not be read.")).toHaveCount(0);
    const { after } = (await calls(page, "change_terms")).pop() as { after: string[] };
    expect(after).toHaveLength(100);
    expect(after[0]).toBe(n === 99 ? "Mojiroku" : "Term 0");

    const named = main.getByText("these were not kept: Mojiroku");
    await expect(named).toHaveCount(n === 99 ? 0 : 1);
    if (n === 99) return;
    // It stays until the term is in the list again.
    await main.getByRole("button", { name: "Delete Term 5", exact: true }).click();
    await expect(terms).toHaveCount(99);
    await expect(named).toBeVisible();
    await add("Mojiroku");
    await expect(terms).toHaveCount(100);
    await expect(named).toHaveCount(0);
    // Deleting it on purpose brings no message back.
    await main.getByRole("button", { name: "Delete Mojiroku", exact: true }).click();
    await expect(terms).toHaveCount(99);
    await expect(named).toHaveCount(0);
  });
