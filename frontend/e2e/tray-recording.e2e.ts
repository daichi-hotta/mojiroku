// Starting and stopping a recording from the menu bar icon (Issue #630).
import { expect, test, type Locator, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

async function open(page: Page, flags = "") {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(`/?${flags}`);
  await expect(page.getByRole("button", { name: "Settings" })).toBeVisible();
  const click = (start: boolean) => page.evaluate((s) => window.__e2e!.emit("tray://record", s), start);
  const calls = (cmd: string) =>
    page.evaluate((c) => window.__e2e!.calls.filter((x) => x.cmd === c).map((x) => x.args), cmd);
  // What the entry offered last.
  const entry = async () => (await calls("set_tray_recording")).pop();
  return { click, calls, entry };
}

test("the entry starts a meeting, then stops and saves it", async ({ page }) => {
  const { click, calls, entry } = await open(page);
  await expect.poll(entry).toEqual({ recording: false, paused: false, enabled: true });
  // A late click on "Stop" starts nothing.
  await click(false);
  await click(true);
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });
  expect(await calls("start_meeting_recording")).toEqual([{ withoutMic: false }]);
  expect(await calls("stop_meeting_recording")).toEqual([]);
  await expect(page.getByRole("button", { name: /^Stop/ })).toBeVisible();

  // Nor does a late click on "Record" start a second one.
  await click(true);
  await click(false);
  await expect.poll(entry).toEqual({ recording: false, paused: false, enabled: true });
  expect(await calls("start_meeting_recording")).toHaveLength(1);
  expect(await calls("stop_meeting_recording")).toHaveLength(1);
});

test("it stops a recording of the microphone, and is locked while that is saved", async ({ page }) => {
  const { click, calls, entry } = await open(page, "slowstop=1");
  await page.getByRole("button", { name: /^In person/ }).click();
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });
  await click(false);
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: false });
  await click(false);
  await click(true);
  await page.evaluate(() => window.__e2e!.emit("e2e://release-stop", null));
  await expect.poll(entry).toEqual({ recording: false, paused: false, enabled: true });
  expect(await calls("stop_mic_recording")).toHaveLength(1);
  expect(await calls("start_meeting_recording")).toEqual([]);
});

test("it leaves the microphone out when Home does, and after the permission was missing", async ({ page }) => {
  const { click, calls } = await open(page, "denied=1");
  await page.getByRole("switch", { name: "Leave my voice out" }).click();
  await click(true);
  await expect(page.getByRole("switch", { name: "Leave my voice out" })).toHaveCount(0);
  await page.evaluate(() => window.__e2e!.emit("e2e://grant", null));
  await click(true);
  await expect.poll(() => calls("start_meeting_recording")).toEqual([{ withoutMic: true }]);
});

test("without the permission the meeting screen explains it", async ({ page }) => {
  const { click, calls, entry } = await open(page, "denied=1");
  await click(true);
  await expect(page.getByRole("main").getByText(/permission|System Settings/i).first()).toBeVisible();
  expect(await calls("start_meeting_recording")).toEqual([]);
  expect(await entry()).toEqual({ recording: false, paused: false, enabled: true });
});

test("a line that is being corrected stays open when a recording starts and stops", async ({ page }) => {
  const { click, entry } = await open(page);
  const main = page.getByRole("main");
  const recording = page.getByRole("button", { name: "Weekly product sync 32 min" });
  const field = main.getByRole("textbox", { name: "Edit this line" });
  await recording.click();
  await main.getByRole("button", { name: "Transcript", exact: true }).click();
  await main.locator("li", { hasText: "QA can run" }).hover();
  await main.locator("li", { hasText: "QA can run" }).getByRole("button", { name: "Edit this line" }).click();
  await field.fill("QA runs it on Friday.");
  for (const [start, recordingNow] of [[true, true], [false, false]]) {
    await click(start);
    await expect.poll(entry).toEqual({ recording: recordingNow, paused: false, enabled: true });
    await expect(field).toHaveCount(0);
    await recording.click();
    await expect(field).toHaveValue("QA runs it on Friday.");
  }
  // Cancelled, it is gone for good.
  await field.press("Escape");
  await page.getByRole("button", { name: "History", exact: true }).click();
  await recording.click();
  await main.getByRole("button", { name: "Transcript", exact: true }).click();
  await expect(main.locator("li", { hasText: "QA can run" })).toBeVisible();
  await expect(field).toHaveCount(0);
});

test("a second entry pauses and resumes the recording", async ({ page }) => {
  const { click, calls, entry } = await open(page);
  const pause = (paused: boolean) => page.evaluate((p) => window.__e2e!.emit("tray://pause", p), paused);
  // Without a recording a late click does nothing.
  await pause(true);
  await click(true);
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });
  expect(await calls("pause_recording")).toEqual([]);

  await pause(true);
  await expect.poll(entry).toEqual({ recording: true, paused: true, enabled: true });
  await expect(page.getByRole("main").getByRole("button", { name: "Resume" })).toBeVisible();
  await pause(false);
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });

  // The next recording does not begin paused.
  await pause(true);
  await expect.poll(entry).toEqual({ recording: true, paused: true, enabled: true });
  await click(false);
  await expect.poll(entry).toEqual({ recording: false, paused: false, enabled: true });
});

test("text that is being typed stays on the screen when a recording starts and stops", async ({ page }) => {
  const { click, calls, entry } = await open(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "AI models" }).click();
  await page.getByRole("button", { name: "Add template" }).click();
  const field = page.getByRole("textbox", { name: "Instruction" });
  await field.fill("List the risks.");
  await click(true);
  await expect(page.getByText("Recording started")).toBeVisible();
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });
  await expect(field).toHaveValue("List the risks.");
  await click(false);
  await expect(page.getByText("Recording saved")).toBeVisible();
  expect(await calls("stop_meeting_recording")).toHaveLength(1);
  await expect(field).toHaveValue("List the risks.");
  // Without the field it is as before.
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await click(true);
  await expect(page.getByRole("button", { name: /^Stop/ })).toBeVisible();
});

test("a missing permission does not close a field either", async ({ page }) => {
  const { click } = await open(page, "denied=1");
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "AI models" }).click();
  await page.getByRole("textbox", { name: "New term" }).fill("Kisaragi");
  await click(true);
  await expect(page.getByText("System audio permission needed")).toBeVisible();
  await expect(page.getByRole("textbox", { name: "New term" })).toHaveValue("Kisaragi");
  await page.getByRole("status").getByRole("button", { name: "Open", exact: true }).click();
  await expect(page.getByRole("button", { name: "Open System Settings" })).toBeVisible();
});

test("files chosen after a recording started are not added", async ({ page }) => {
  const { click, calls, entry } = await open(page, "slowdialog=1");
  await page.getByRole("button", { name: /^Audio file/ }).click();
  await click(true);
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });
  await page.evaluate(() => window.__e2e!.emit("e2e://release-dialog", null));
  await expect(page.getByText("A meeting is being recorded")).toBeVisible();
  expect(await calls("transcribe_file")).toEqual([]);
  await expect(page.getByRole("button", { name: /^Stop/ })).toBeVisible();
});

const settings = async (page: Page) => {
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "AI models" }).click();
};
const transcript = async (page: Page) => {
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await page.getByRole("main").getByRole("button", { name: "Transcript", exact: true }).click();
};
// Opens the field and gives it. The text is typed by the test.
const FIELDS: Record<string, (page: Page) => Promise<Locator>> = {
  "a term that is being changed": async (page) => {
    await settings(page);
    return page.getByRole("list", { name: "Terms" }).getByRole("textbox").first();
  },
  "an API key": async (page) => {
    await settings(page);
    await page.getByRole("radio", { name: /API key/ }).check();
    return page.locator('input[type="password"]');
  },
  "a new tag": async (page) => {
    await transcript(page);
    await page.getByRole("button", { name: /^(Add tags|Tags)/ }).click();
    return page.getByRole("textbox", { name: "New tag" });
  },
  "the text to replace with": async (page) => {
    await transcript(page);
    await page.getByRole("main").getByRole("button", { name: "Find in transcript" }).click();
    await page.getByRole("main").getByRole("textbox", { name: "Find in transcript" }).fill("the");
    await page.getByRole("button", { name: "Replace", exact: true }).click();
    return page.getByRole("textbox", { name: "Replace with" });
  },
};
for (const [name, openField] of Object.entries(FIELDS)) {
  test(`${name} is kept when a recording starts and stops`, async ({ page }) => {
    const { click, entry } = await open(page, "terms=1");
    const field = await openField(page);
    const input = (await field.elementHandle())!;
    await field.fill("Kisaragi");
    await click(true);
    await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });
    await click(false);
    await expect(page.getByText("Recording saved")).toBeVisible();
    // The very same field, with its text.
    expect(await input.inputValue()).toBe("Kisaragi");
    expect(await input.isVisible()).toBe(true);
  });
}

test("a question typed in a closed drawer is kept too", async ({ page }) => {
  const { click, entry } = await open(page);
  await transcript(page);
  await page.getByRole("button", { name: "Ask", exact: true }).click();
  const field = page.getByPlaceholder("Ask about this recording");
  await field.fill("Who tests it?");
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  await click(true);
  await expect.poll(entry).toEqual({ recording: true, paused: false, enabled: true });
  await page.getByRole("button", { name: "Ask", exact: true }).click();
  await expect(field).toHaveValue("Who tests it?");
});

test("a title that a search hides holds no page back, and the message goes with the recording", async ({ page }) => {
  const { click } = await open(page);
  await page.getByRole("button", { name: "History", exact: true }).click();
  const main = page.getByRole("main");
  await main.getByRole("button", { name: /^More/ }).first().click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  const title = main.locator(".ring-brand\\/16 input");
  await title.fill("Another title");
  await click(true);
  await expect(page.getByText("Recording started")).toBeVisible();
  await click(false);
  await expect(page.getByText("Recording saved")).toBeVisible();
  await expect(page.getByText("Recording started")).toHaveCount(0);

  await main.getByPlaceholder(/search/i).fill("nothing has these words");
  await expect(title).toHaveCount(0);
  await click(true);
  await expect(page.getByRole("button", { name: /^Stop/ })).toBeVisible();
});

test("files chosen while a recording still starts are not added", async ({ page }) => {
  const { click, calls } = await open(page, "slowdialog=1&slowstart=1");
  await page.getByRole("button", { name: /^Audio file/ }).click();
  await click(true);
  await expect.poll(() => calls("start_meeting_recording")).toHaveLength(1);
  await page.evaluate(() => window.__e2e!.emit("e2e://release-dialog", null));
  await expect(page.getByText("A meeting is being recorded")).toBeVisible();
  expect(await calls("transcribe_file")).toEqual([]);
});
