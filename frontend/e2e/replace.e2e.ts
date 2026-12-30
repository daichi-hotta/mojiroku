// The Undo of "Replace all" (Issue #621) in a long transcript, and after its recording was left.
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

test("undo keeps the place in the transcript, and reaches a recording that was opened again", async ({ page }) => {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto("/?series=1");
  const main = page.getByRole("main");
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const line = (text: string) => main.locator("li p", { hasText: text });
  const openMeeting = async () => {
    await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
    await main.getByRole("button", { name: "Weekly product sync #1" }).click();
    await main.getByRole("button", { name: "Transcript", exact: true }).click();
  };
  const replaceAll = async () => {
    await button("Find in transcript").click();
    await main.getByRole("textbox", { name: "Find in transcript" }).fill("week 1 notes");
    // The row is closed each time the search opens, so this click opens it.
    await button("Replace").click();
    await main.getByRole("textbox", { name: "Replace with" }).fill("Sprint");
    await button("Replace all").click();
  };

  await openMeeting();
  await replaceAll();
  await line("Sprint, part 40.").scrollIntoViewIfNeeded();
  await button("Undo").click();
  await expect(line("Week 1 notes, part 40.")).toBeInViewport();
  // Longer than a smooth scroll to the first match takes.
  await page.waitForTimeout(800);
  await expect(line("Week 1 notes, part 40.")).toBeInViewport();

  await button("Close").click();
  await replaceAll();
  await openMeeting();
  await expect(line("Sprint, part 1.")).toBeVisible();
  await button("Undo").last().click();
  await expect(line("Week 1 notes, part 1.")).toBeVisible();
});

/** Open the transcript of the meeting with 40 lines, with the replacing of these words filled in. */
async function openReplace(page: Page, words: string, to: string, flags = "") {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(`/?series=1${flags}`);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  const main = page.getByRole("main");
  await main.getByRole("button", { name: "Weekly product sync #1" }).click();
  await main.getByRole("button", { name: "Transcript", exact: true }).click();
  await main.getByRole("button", { name: "Find in transcript" }).click();
  const find = main.getByRole("textbox", { name: "Find in transcript" });
  await find.fill(words);
  await main.getByRole("button", { name: "Replace", exact: true }).click();
  await main.getByRole("textbox", { name: "Replace with" }).fill(to);
  const line = (text: string) => main.locator("li", { hasText: text });
  const edit = async (text: string) => {
    await line(text).hover();
    await line(text).getByRole("button", { name: "Edit this line" }).click();
  };
  return { main, find, line, edit, button: (name: string) => page.getByRole("button", { name, exact: true }) };
}

test("the next match after a corrected line is not passed over", async ({ page }) => {
  const { main, line, edit, button } = await openReplace(page, "part 3", "x");
  await expect(main.getByText("1 / 10")).toBeVisible();
  await edit("part 3.");
  await main.getByRole("textbox").last().fill("Something else");
  await page.keyboard.press("Enter");
  await expect(main.getByText("1 / 9")).toBeVisible();
  await button("Next match").click();
  await expect(main.getByText("1 / 9")).toBeVisible();
  await expect(line("part 30.")).toBeInViewport();
  await button("Next match").click();
  await expect(main.getByText("2 / 9")).toBeVisible();
});

test("Undo restores the text of an open line, and says when it is refused", async ({ page }) => {
  const { main, line, edit, button } = await openReplace(page, "week 1 notes", "Sprint");
  await button("Replace all").click();
  await edit("Sprint, part 2.");
  await expect(main.getByRole("textbox").last()).toHaveValue("Sprint, part 2.");
  await button("Undo").click();
  await expect(main.getByRole("textbox").last()).toHaveValue("Week 1 notes, part 2.");
  await main.getByRole("textbox").last().press("Escape");

  await button("Replace all").click();
  await edit("Sprint, part 2.");
  await main.getByRole("textbox").last().fill("Something else");
  await page.keyboard.press("Enter");
  await expect(line("Something else")).toBeVisible();
  await button("Undo").last().click();
  await expect(page.getByText("Transcript could not be undone, so nothing was changed")).toBeVisible();
  await expect(line("Sprint, part 1.")).toBeVisible();
});

test("an Undo refused by running work stays until that work has ended", async ({ page }) => {
  const { main, line, button } = await openReplace(page, "week 1 notes", "Sprint", "&slowsummary=1");
  await button("Replace all").click();
  await main.getByRole("button", { name: "Minutes", exact: true }).click();
  await main.getByRole("button", { name: /^Redo / }).first().click();
  await expect(main.getByRole("button", { name: /^Stop / })).toBeVisible();
  await button("Undo").click();
  await expect(page.getByText("This recording is being processed")).toBeVisible();
  // Longer than any other message stays.
  await page.waitForTimeout(6500);
  await main.getByRole("button", { name: /^Stop / }).click();
  await button("Undo").click();
  await main.getByRole("button", { name: "Transcript", exact: true }).click();
  await expect(line("Week 1 notes, part 1.")).toBeVisible();
  await expect(button("Undo")).toHaveCount(0);
});

test("replaced lines show also when the recording cannot be read again", async ({ page }) => {
  const { line, button } = await openReplace(page, "week 1 notes", "Sprint", "&unreadjoin=1");
  await button("Replace all").click();
  await expect(line("Sprint, part 1.")).toBeVisible();
  await expect(button("Replace all")).toBeDisabled();
});

test("Escape during a Japanese conversion keeps both texts", async ({ page }) => {
  const { main, find } = await openReplace(page, "notes", "Sprint");
  await find.dispatchEvent("keydown", { key: "Escape", isComposing: true });
  await expect(main.getByRole("textbox", { name: "Replace with" })).toHaveValue("Sprint");
  await find.press("Escape");
  await expect(find).toHaveCount(0);
});
