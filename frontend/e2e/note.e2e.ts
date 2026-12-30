// The user's own note to a recording (Issue #644).
import { expect, test, type Page } from "@playwright/test";

const saves = (page: Page) =>
  page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "set_recording_note").map((c) => c.args));
const box = (page: Page) => page.getByRole("textbox", { name: "Note" });
const openNote = async (page: Page, flags = "") => {
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await page.getByRole("main").getByRole("button", { name: "Note", exact: true }).click();
};
const startMeeting = async (page: Page, flags = "") => {
  await page.goto(`/?${flags}`);
  await page.getByRole("main").getByRole("button", { name: /online meeting/i }).click();
  await page.getByRole("main").getByRole("button", { name: "Note", exact: true }).click();
  await expect(box(page)).toBeFocused();
};

test("a note is saved while the user writes, and is there again after another tab", async ({ page }) => {
  await openNote(page, "note=1");
  await expect(box(page)).toHaveValue("Ask for the price again\nhttps://example.com");
  await box(page).fill("First");
  await expect(page.getByRole("status").getByText("Saved")).toBeVisible();
  await box(page).fill("Second");
  await page.getByRole("main").getByRole("button", { name: "Transcript", exact: true }).click();
  await page.getByRole("main").getByRole("button", { name: "Note", exact: true }).click();
  await expect(box(page)).toHaveValue("Second");
  await expect.poll(() => saves(page)).toEqual([
    { recordingId: "rec-1", content: "First" },
    { recordingId: "rec-1", content: "Second" },
  ]);
});

test("a note that could not be saved stays and can be saved again", async ({ page }) => {
  await openNote(page, "notefails=1");
  await box(page).fill("Ask again");
  const alert = page.getByRole("alert").filter({ hasText: "The note could not be saved" });
  await expect(alert).toBeVisible();
  await expect(box(page)).toHaveValue("Ask again");
  await alert.getByRole("button", { name: "Retry" }).click();
  await expect(alert).toHaveCount(0);
  await expect(page.getByRole("status").getByText("Saved")).toBeVisible();
});

test("a note that cannot be read is not replaced", async ({ page }) => {
  await openNote(page, "nonote=1&note=1");
  await expect(page.getByText(/The note could not be read/)).toBeVisible();
  await expect(box(page)).toHaveCount(0);
  await page.getByRole("button", { name: "Retry" }).click();
  await expect(box(page)).toHaveValue(/Ask for the price/);
  expect(await saves(page)).toEqual([]);
});

test("the note of a meeting survives a look at another page", async ({ page }) => {
  await startMeeting(page);
  await box(page).fill("Ask for the price again");
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("navigation").getByRole("button", { name: /^Meeting in progress/ }).click();
  await expect(box(page)).toHaveValue("Ask for the price again");
});

test("when nothing was recorded, the note can still be copied", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await startMeeting(page, "failstop=1");
  await box(page).fill("Ask for the price again");
  await page.getByRole("button", { name: "Stop & save" }).click();
  await page.getByRole("button", { name: "Copy the note" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("Ask for the price again");
});

test("a note that Stop could not save is saved again at once", async ({ page }) => {
  await startMeeting(page, "notefails=1");
  await box(page).fill("Ask for the price again");
  await page.getByRole("button", { name: "Stop & save" }).click();
  await expect.poll(() => saves(page)).toEqual([{ recordingId: "rec-2", content: "Ask for the price again" }]);
  await page.getByRole("main").getByRole("button", { name: "Note", exact: true }).click();
  await expect(box(page)).toHaveValue("Ask for the price again");
  await expect(page.getByText(/The note could not be saved/)).toHaveCount(0);
});

test("a note that cannot be saved at all can be copied, and is on the page of the recording", async ({ page }) => {
  await startMeeting(page, "notefails=2");
  await box(page).fill("Ask for the price again");
  await page.getByRole("button", { name: "Stop & save" }).click();
  await expect(page.getByText(/The note could not be saved/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy the note" })).toBeVisible();
  // Its page saves it, so the message has nothing to say any more.
  await page.getByRole("main").getByRole("button", { name: "Note", exact: true }).click();
  await expect(box(page)).toHaveValue("Ask for the price again");
  await expect(page.getByText(/The note could not be saved/)).toHaveCount(0);
});

test("a failed copy says nothing when the note was saved in the meantime", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: () => new Promise((_, refuse) => Object.assign(window, { refuse })) },
    });
  });
  await startMeeting(page, "notefails=2");
  await box(page).fill("Ask for the price again");
  await page.getByRole("button", { name: "Stop & save" }).click();
  await page.getByRole("button", { name: "Copy the note" }).click();
  await page.getByRole("main").getByRole("button", { name: "Note", exact: true }).click();
  await expect(page.getByText(/The note could not be saved/)).toHaveCount(0);
  await expect.poll(() => saves(page)).toHaveLength(2);
  await page.evaluate(async () => {
    (window as unknown as { refuse: (e: string) => void }).refuse("refused");
    await new Promise((done) => setTimeout(done, 300));
  });
  await expect(page.getByText(/Copying failed/)).toHaveCount(0);
});

test("when copying the note fails, it can be copied again", async ({ page }) => {
  await page.addInitScript(() => {
    const written: string[] = [];
    Object.assign(window, { written });
    let fails = true;
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async (text: string) => { if (fails) { fails = false; throw "refused"; } written.push(text); } },
    });
  });
  await startMeeting(page, "failstop=1");
  await box(page).fill("Ask for the price again");
  await page.getByRole("button", { name: "Stop & save" }).click();
  await page.getByRole("button", { name: "Copy the note" }).click();
  await expect(page.getByText("Copying failed: refused")).toBeVisible();
  await page.getByRole("button", { name: "Copy the note" }).click();
  await expect(page.getByText("Copied")).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { written: string[] }).written)).toEqual(["Ask for the price again"]);
});

test("a text over the limit is cut with a message, also during the meeting", async ({ page }) => {
  await startMeeting(page);
  await box(page).fill("a".repeat(19_999));
  await expect(page.getByText("A note can have up to 20,000 characters")).toHaveCount(0);
  await box(page).press("End");
  await page.keyboard.insertText("bcd");
  await expect(box(page)).toHaveValue(/ab$/);
  await expect(page.getByText("A note can have up to 20,000 characters")).toBeVisible();
});

test("the time of the meeting goes before the line, or on a new one", async ({ page }) => {
  await page.clock.install();
  await startMeeting(page);
  await box(page).fill("Price\nDate");
  await page.clock.fastForward("01:05");
  await page.getByRole("button", { name: "Add the time" }).click();
  await expect(box(page)).toHaveValue(/^Price\n\[01:0[5-7]\] Date$/);
  await expect(box(page)).toBeFocused();
  await page.keyboard.type("!");
  await expect(box(page)).toHaveValue(/Date!$/);
  // This line has a time now, so the next one starts a new line.
  await page.getByRole("button", { name: "Add the time" }).click();
  await page.keyboard.type("Who?");
  await expect(box(page)).toHaveValue(/Date!\n\[01:0[5-7]\] Who\?$/);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("navigation").getByRole("button", { name: /^Meeting in progress/ }).click();
  await expect(box(page)).toHaveValue(/Who\?$/);
});

test("Undo takes an added time back", async ({ page }) => {
  await startMeeting(page);
  await box(page).fill("Price");
  await page.getByRole("button", { name: "Add the time" }).click();
  await expect(box(page)).toHaveValue(/^\[00:0\d\] Price$/);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(box(page)).toHaveValue("Price");
});

test("a time in the note plays the recording from there", async ({ page }) => {
  await openNote(page, "audio=1");
  await box(page).fill("[00:14] Who drafts it?\n10:30 lunch\n[99:00] After the end");
  const times = page.getByRole("list", { name: "Times in the note" }).getByRole("button");
  await expect(times).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Add the time" })).toHaveCount(0);
  await times.click();
  await expect(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  // Now the player has a place, and its time can go into the note.
  await box(page).press("ControlOrMeta+End");
  await page.getByRole("button", { name: "Add the time" }).click();
  await expect(box(page)).toHaveValue(/After the end\n\[00:\d\d\] $/);
});

test("without audio a time in the note is only text", async ({ page }) => {
  await openNote(page);
  await box(page).fill("[00:14] Who drafts it?");
  await expect(page.getByRole("status").getByText("Saved")).toBeVisible();
  await expect(page.getByRole("list", { name: "Times in the note" })).toHaveCount(0);
});

test("the time is that of the sound, and the button goes to the line where the cursor was", async ({ page }) => {
  await startMeeting(page, "slept=1");
  await box(page).fill("One\nTwo\nThree");
  await box(page).press("ControlOrMeta+Home");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Add the time" })).toBeFocused();
  await page.keyboard.press("Space");
  await expect(box(page)).toHaveValue("[12:34] One\nTwo\nThree");
});

test("a time that no longer fits says so", async ({ page }) => {
  await startMeeting(page);
  const long = "a".repeat(19_995);
  await box(page).fill(long);
  await page.getByRole("button", { name: "Add the time" }).click();
  await expect(page.getByText("A note can have up to 20,000 characters")).toBeVisible();
  await expect(box(page)).toHaveValue(long);
});
