// Minutes kept as files in a folder of the user (ADR-0092).
import { expect, test, type Page } from "@playwright/test";

const files = (page: Page) =>
  page.evaluate(() =>
    // Right after the page has loaded, the fake backend may still be on its way.
    (window.__e2e?.calls ?? [])
      .filter((c) => c.cmd === "save_minutes_file")
      .map((c) => c.args as { recordingId: string; date: string; content: string }),
  );
const owed = (page: Page) =>
  page.evaluate(() => (window.__e2e?.calls ?? []).filter((c) => c.cmd === "owe_minutes_file").map((c) => c.args));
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
  expect(file).toMatchObject({ recordingId: "rec-1", date: expect.stringMatching(/^\d{4}-\d\d-\d\d$/) });
  expect(await owed(page)).toEqual([{ recordingId: "rec-1", newMinutes: true }]);
  expect(file.content).toContain('title: "Weekly product sync"');
  expect(file.content).toContain("## Minutes");
  expect(file.content).toContain("## Transcript");
});

test("leaving the page brings the file up to date, but makes none", async ({ page }) => {
  await open(page, "folder=1");
  await make(page);
  await expect.poll(async () => (await files(page)).length).toBe(1);
  await leave(page);
  await expect.poll(async () => (await files(page)).length).toBe(2);
  expect(await owed(page)).toEqual([
    { recordingId: "rec-1", newMinutes: true },
    { recordingId: "rec-1", newMinutes: false },
  ]);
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

test("a file that is owed is written at the next start", async ({ page }) => {
  await page.goto("/?folder=1&owed=1");
  await expect.poll(async () => (await files(page)).map((f) => f.recordingId)).toEqual(["rec-1"]);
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
  await expect.poll(async () => (await files(page)).map((f) => f.recordingId)).toEqual(["rec-1"]);
});

test("minutes that did not get into the old folder go into the new one", async ({ page }) => {
  await open(page, "folder=gone");
  await make(page);
  await expect.poll(async () => (await files(page)).length).toBe(1);
  await page.getByRole("navigation").getByRole("button", { name: "Settings" }).click();
  await page.getByRole("main").getByRole("button", { name: "Integrations" }).click();
  await expect.poll(async () => (await files(page)).length).toBe(2);
  await page.getByRole("button", { name: "Change the folder for minutes" }).click();
  await expect.poll(async () => (await files(page)).length).toBe(3);
  expect((await files(page))[2].recordingId).toBe("rec-1");
});

test("an undo after the page was left reaches the file", async ({ page }) => {
  await open(page, "folder=1");
  const main = page.getByRole("main");
  await main.getByRole("button", { name: "Transcript", exact: true }).click();
  await main.getByRole("button", { name: "Find in transcript" }).click();
  await main.getByRole("textbox", { name: "Find in transcript" }).fill("release");
  await main.getByRole("button", { name: "Replace", exact: true }).click();
  await main.getByRole("textbox", { name: "Replace with" }).fill("launch");
  await main.getByRole("button", { name: "Replace all" }).click();
  const undo = page.getByRole("button", { name: "Undo" });
  await expect(undo).toBeVisible();
  await leave(page);
  await expect.poll(async () => (await files(page)).length).toBe(1);
  await undo.click();
  await expect.poll(async () => (await files(page)).length).toBe(2);
});

test("a name that is saved after the page was left reaches the file", async ({ page }) => {
  await open(page, "folder=1&slowname=1");
  await page.getByRole("main").getByRole("button", { name: "SPEAKER_01" }).first().click();
  const name = page.getByRole("dialog").getByRole("textbox", { name: "Name" });
  await name.fill("Sam");
  await name.press("Enter");
  await expect.poll(() => page.evaluate(() => window.__e2e!.calls.some((c) => c.cmd === "rename_speaker"))).toBe(true);
  await leave(page);
  await expect.poll(async () => (await files(page)).length).toBe(1);
  await page.evaluate(() => window.__e2e!.emit("e2e://named", null));
  await expect.poll(async () => (await files(page)).length).toBe(2);
});

test("a file keeps its day", async ({ page }) => {
  await page.goto("/?folder=1&owed=old");
  await expect.poll(async () => (await files(page)).map((f) => f.date)).toEqual(["2026-01-02"]);
  expect((await files(page))[0].content).toContain("\ndate: 2026-01-02\n");
});

const choose = async (page: Page, flags: string) => {
  await page.goto(`/?${flags}`);
  await leave(page);
  await page.getByRole("main").getByRole("button", { name: "Select", exact: true }).click();
  return page.getByRole("main");
};

test("chosen recordings are saved to the folder, those without minutes are not", async ({ page }) => {
  const main = await choose(page, "folder=1");
  const save = main.getByRole("button", { name: "Save to folder" });
  await main.getByRole("checkbox", { name: "Interview notes" }).check();
  await expect(save).toBeDisabled();
  await main.getByRole("button", { name: "Select all" }).click();
  await save.click();
  await expect(page.getByText("The minutes of 1 recording are in the folder. 2 without minutes left out.")).toBeVisible();
  expect((await files(page)).map((f) => f.recordingId)).toEqual(["rec-1"]);
  await expect(main.getByText("3 selected")).toBeVisible();
});

test("chosen recordings that cannot be saved are counted", async ({ page }) => {
  const main = await choose(page, "folder=gone");
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Save to folder" }).click();
  await expect(page.getByText("The minutes of 1 recording could not be saved. First reason: The folder is missing")).toBeVisible();
});

test("a job during the save costs another try, and only real files are counted", async ({ page }) => {
  for (const [between, said] of [
    [1, "The minutes of 1 recording are in the folder."],
    [2, "The minutes of 1 recording could not be saved."],
  ] as const) {
    const main = await choose(page, `folder=1&between=${between}`);
    await main.getByRole("button", { name: "Select all" }).click();
    await main.getByRole("button", { name: "Save to folder" }).click();
    await expect(page.getByText(said)).toBeVisible();
    expect(await files(page)).toHaveLength(2);
  }
});

test("a recording deleted during the save is no error of the folder", async ({ page }) => {
  const main = await choose(page, "folder=1&minutes=2&meanwhile=deleted");
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Save to folder" }).click();
  await expect(page.getByText("The minutes of 1 recording are in the folder. 1 without minutes left out. 1 already deleted.")).toBeVisible();
});

test("a folder given up during the save is named as the reason", async ({ page }) => {
  const main = await choose(page, "folder=1&minutes=2&meanwhile=nofolder");
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Save to folder" }).click();
  await expect(page.getByText("First reason: No folder is chosen for the minutes")).toBeVisible();
});

test("without a folder the history offers no saving", async ({ page }) => {
  const main = await choose(page, "");
  await main.getByRole("button", { name: "Select all" }).click();
  await expect(main.getByRole("button", { name: "Tags" })).toBeEnabled();
  await expect(main.getByRole("button", { name: "Save to folder" })).toHaveCount(0);
});
