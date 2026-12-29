// A passage of a recording is taken out: its lines and its sound (ADR-0095).
import { expect, test, type Locator, type Page } from "@playwright/test";

const start = async (page: Page, flags = "audio=1") => {
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  const main = page.getByRole("main");
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Remove a passage" }).click();
  return main;
};
const pick = (page: Page, text: string) => page.getByRole("button", { name: new RegExp(`^Choose for removal .*${text}`) });
// At the edge: the button for the time lies over the line, where it is depends on the font.
const choose = (line: Locator) => line.click({ position: { x: 3, y: 3 } });
const removals = (page: Page) => page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "remove_passage").map((c) => c.args));

test("the lines between two clicks go after a question", async ({ page }) => {
  const main = await start(page);
  const remove = main.getByRole("button", { name: "Remove passage" });
  await expect(remove).toBeDisabled();
  await choose(pick(page, "Then we ship"));
  await expect(main.getByText("(1 line)")).toBeVisible();
  await choose(pick(page, "QA can run"));
  await expect(main.getByText("(2 lines)")).toBeVisible();
  await expect(pick(page, "QA can run")).toHaveAttribute("aria-pressed", "true");
  await expect(pick(page, "Let's start")).toHaveAttribute("aria-pressed", "false");
  await remove.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Remove 2 lines and their audio?")).toBeVisible();
  // To the end of the audio, not only of the line.
  await expect(dialog.getByText("The audio of 00:04 – the end becomes silent.")).toBeVisible();
  await expect(dialog.getByText("All live captions")).toHaveCount(0);
  await expect(dialog.getByText("The minutes stay as they are")).toBeVisible();
  expect(await removals(page)).toEqual([]);
  const before = await page.locator("audio").getAttribute("src");
  await dialog.getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("Removed 2 lines and their audio.")).toBeVisible();
  expect(await removals(page)).toEqual([{ recordingId: "rec-1", startMs: 4200, endMs: null, lines: 2 }]);
  await expect(main.locator("li p", { hasText: "QA can run" })).toHaveCount(0);
  await expect(main.locator("li p", { hasText: "Let's start" })).toBeVisible();
  await expect(remove).toHaveCount(0);
  // The player does not go on with the sound it has.
  await expect(page.locator("audio")).not.toHaveAttribute("src", before!);
});

test("a third click begins anew, and the times still play", async ({ page }) => {
  const main = await start(page);
  await choose(pick(page, "Let's start"));
  await expect(main.getByText("Click the last line to remove more.")).toBeVisible();
  await choose(pick(page, "Then we ship"));
  await expect(main.getByText("(3 lines)")).toBeVisible();
  await expect(main.getByText("Click another line to choose anew.")).toBeVisible();
  await choose(pick(page, "QA can run"));
  await expect(main.getByText("(1 line)")).toBeVisible();
  await main.getByRole("button", { name: /^Play from here/ }).first().click();
  await expect(main.getByText("(1 line)")).toBeVisible();
});

test("Escape closes the question, then the choosing", async ({ page }) => {
  const main = await start(page);
  await choose(pick(page, "QA can run"));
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
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Remove passage" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("The audio could not be silenced")).toBeVisible();
  await expect(main.locator("li p", { hasText: "QA can run" })).toBeVisible();
  // The choice stays for the next try, also after the lines were read again.
  await expect.poll(() => page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "get_recording").length)).toBeGreaterThan(1);
  await expect(main.getByText("(1 line)")).toBeVisible();
});

test("the player reads the audio again when only the lines could not go", async ({ page }) => {
  const main = await start(page, "audio=1&cutfail=lines");
  const before = await page.locator("audio").getAttribute("src");
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Remove passage" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("The audio is silent now, but the lines could not be deleted")).toBeVisible();
  await expect(page.locator("audio")).not.toHaveAttribute("src", before!);
});

test("a failure halfway says that a part of the audio is silent", async ({ page }) => {
  const main = await start(page, "audio=1&cutfail=half");
  const before = await page.locator("audio").getAttribute("src");
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Remove passage" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("Only part of the audio is silent now")).toBeVisible();
  await expect(page.locator("audio")).not.toHaveAttribute("src", before!);
});

test("one translation without a caption does not mean that all captions go", async ({ page }) => {
  const main = await start(page, "audio=1&lonetranslation=1");
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Remove passage" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Live captions and live translations that were saved without times go too.")).toBeVisible();
  await expect(dialog.getByText("All live captions")).toHaveCount(0);
});

test("answers that can quote the passage go", async ({ page }) => {
  await page.goto("/?audio=1");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  const main = page.getByRole("main");
  const drawer = page.getByRole("dialog");
  const answer = drawer.getByText("QA runs the checklist on Thursday, and the beta ships on Friday.");
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  await drawer.getByRole("textbox", { name: "Ask about this recording" }).fill("When do we ship?");
  await page.keyboard.press("Enter");
  await expect(answer).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(drawer).toHaveCount(0);
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Remove a passage" }).click();
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Remove passage" }).click();
  await drawer.getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("Removed 1 line and its audio.")).toBeVisible();
  await main.getByRole("button", { name: "Ask", exact: true }).click();
  await expect(drawer.getByRole("textbox", { name: "Ask about this recording" })).toBeVisible();
  await expect(answer).toHaveCount(0);
});

test("the question says that captions without times all go", async ({ page }) => {
  for (const flag of ["oldcaptions", "nocaptions"]) {
    const main = await start(page, `audio=1&${flag}=1`);
    await choose(pick(page, "QA can run"));
    await main.getByRole("button", { name: "Remove passage" }).click();
    await expect(page.getByRole("dialog").getByText("All live captions and live translations of this recording go too")).toBeVisible();
  }
});

test("lines go also when the audio was deleted before", async ({ page }) => {
  await page.goto("/?audio=1");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  const main = page.getByRole("main");
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Delete only the audio" }).click();
  await page.getByRole("dialog").getByRole("button", { name: /^Delete/ }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Remove a passage" }).click();
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Remove passage" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("Remove 1 line?")).toBeVisible();
  await expect(dialog.getByText("The audio of")).toHaveCount(0);
  await dialog.getByRole("button", { name: "Remove passage" }).click();
  await expect(page.getByText("Removed 1 line.")).toBeVisible();
});

test("the file in the folder for minutes loses the lines at once", async ({ page }) => {
  const main = await start(page, "audio=1&folder=1&minutes=2");
  await choose(pick(page, "QA can run"));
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

test("the lines are gone also when the page was opened again and cannot be read", async ({ page }) => {
  const main = await start(page, "audio=1&slowcut=1&unreadjoin=1");
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Remove passage" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove passage" }).click();
  await expect.poll(async () => (await removals(page)).length).toBe(1);
  await page.evaluate(() => {
    const button = [...document.querySelectorAll<HTMLElement>("nav button")].find((b) => b.textContent === "History")!;
    button.click();
  });
  await page.getByRole("button", { name: /^Weekly product sync/ }).first().click();
  await main.getByRole("button", { name: "Transcript", exact: true }).click();
  await expect(main.locator("li p", { hasText: "QA can run" })).toBeVisible();
  // The numbers of the lines are about to change.
  await expect(main.getByRole("button", { name: /^Edit/ }).first()).toBeDisabled();
  await page.evaluate(() => window.__e2e!.emit("e2e://cut", null));
  await expect(page.getByText("Removed 1 line and its audio.")).toBeVisible();
  await expect(main.locator("li p", { hasText: "QA can run" })).toHaveCount(0);
  await expect(main.locator("li p", { hasText: "Then we ship" })).toBeVisible();
});

test("the search ends the choosing, and Escape in a field does not", async ({ page }) => {
  const main = await start(page);
  await choose(pick(page, "QA can run"));
  await main.getByRole("button", { name: "Share", exact: true }).click();
  await expect(page.locator("[data-popover]")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("[data-popover]")).toHaveCount(0);
  await expect(main.getByText("(1 line)")).toBeVisible();
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(main.getByText("(1 line)")).toBeVisible();
  await main.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menuitem", { name: "Rename" }).click();
  await expect(main.getByRole("textbox").first()).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(main.getByText("(1 line)")).toBeVisible();
  await page.keyboard.press("Meta+f");
  await expect(main.getByText("(1 line)")).toHaveCount(0);
  await expect(pick(page, "QA can run")).toHaveCount(0);
});
