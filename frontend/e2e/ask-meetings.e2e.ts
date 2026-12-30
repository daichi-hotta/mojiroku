// A question about the minutes of several recordings (ADR-0096).
import { expect, test, type Page } from "@playwright/test";

const history = async (page: Page, flags: string) => {
  await page.goto(`/?${flags}`);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  return page.getByRole("main");
};
const ask = async (page: Page, question: string) => {
  await page.getByRole("dialog").getByRole("textbox").fill(question);
  await page.keyboard.press("Enter");
};
const calls = (page: Page, cmd: string) =>
  page.evaluate((name) => window.__e2e!.calls.filter((c) => c.cmd === name).map((c) => c.args), cmd);

test("the chosen recordings with minutes are asked, the oldest first", async ({ page }) => {
  const main = await history(page, "series=1&leftout=1");
  await main.getByRole("button", { name: "Select", exact: true }).click();
  await expect(main.getByRole("button", { name: "Ask", exact: true })).toBeDisabled();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText(/^3 recordings · \d+ without minutes are not read\.$/)).toBeVisible();
  await ask(page, "When do we ship?");
  await expect(dialog.getByText("so the oldest 2 were not read")).toBeVisible();
  await expect(dialog.getByText("a part of them was not read")).toBeVisible();
  await expect(dialog.getByText("May be out of date")).toHaveCount(2);
  const [{ meetings }] = (await calls(page, "ask_meetings")) as { meetings: { recording_id: string; day: string }[] }[];
  expect(meetings).toHaveLength(3);
  expect(meetings[2].recording_id).toBe("rec-1");
  expect([...meetings].sort((a, b) => a.day.localeCompare(b.day))).toEqual(meetings);
  // The numbers in the text and in the list are the same.
  await expect(dialog.getByRole("listitem")).toHaveText([/^\[1\]/, /^\[3\].*Weekly product syncMay be out of date$/]);

  // Escape closes the drawer, not the choice behind it.
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(main.getByRole("button", { name: "Done", exact: true })).toBeVisible();
});

test("a meeting behind an answer opens, and the answer is still there afterwards", async ({ page }) => {
  const main = await history(page, "series=1");
  await expect(main.getByRole("button", { name: "Back to the last question" })).toHaveCount(0);
  await main.getByRole("button", { name: "Select", exact: true }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  await ask(page, "When do we ship?");
  await page.getByRole("dialog").getByRole("listitem").last().getByRole("button").click();
  await expect(main.getByRole("heading", { name: "Weekly product sync" })).toBeVisible();

  // The questions of the recording itself are others.
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  await expect(page.getByRole("dialog").getByText("When do we ship?")).toHaveCount(0);
  await page.keyboard.press("Escape");

  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await main.getByRole("button", { name: "Back to the last question" }).click();
  await expect(page.getByRole("dialog").getByText("The beta ships on Friday")).toBeVisible();
});

test("the answers go with a deleted recording", async ({ page }) => {
  const main = await history(page, "series=1");
  await main.getByRole("button", { name: "Select", exact: true }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  await ask(page, "When do we ship?");
  await expect(page.getByRole("dialog").getByText("The beta ships on Friday")).toBeVisible();
  await page.keyboard.press("Escape");
  await main.getByRole("button", { name: "Done", exact: true }).click();
  const back = main.getByRole("button", { name: "Back to the last question" });
  await expect(back).toBeVisible();
  // The number of those without minutes is still said.
  await back.click();
  await expect(page.getByRole("dialog").getByText("without minutes are not read")).toBeVisible();
  await page.keyboard.press("Escape");

  await main.getByRole("button", { name: "Select", exact: true }).click();
  await main.getByRole("checkbox", { name: "Weekly product sync #1" }).click();
  await main.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await expect(main.getByRole("checkbox", { name: "Weekly product sync #1" })).toHaveCount(0);
  await main.getByRole("button", { name: "Done", exact: true }).click();
  await expect(main.getByRole("button", { name: "Select", exact: true })).toBeVisible();
  await expect(back).toHaveCount(0);
});

test("a question that the minutes do not answer has no warning about a missing meeting", async ({ page }) => {
  const main = await history(page, "series=1");
  await main.getByRole("button", { name: "Select", exact: true }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  await ask(page, "Where is the new office?");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("The minutes of these meetings do not say.")).toBeVisible();
  await expect(dialog.getByText("No meeting could be shown")).toHaveCount(0);
});

test("a running question about several recordings can be stopped", async ({ page }) => {
  const main = await history(page, "series=1&slowask=1");
  await main.getByRole("button", { name: "Select", exact: true }).click();
  await main.getByRole("checkbox", { name: "Weekly product sync" }).first().click();
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  await ask(page, "When do we ship?");
  await page.getByRole("dialog").getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByRole("dialog").getByRole("textbox")).toHaveValue("When do we ship?");
  expect(await calls(page, "cancel_ask")).toEqual([{ recordingId: expect.stringMatching(/^\+/) }]);
});
