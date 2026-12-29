// Tags of recordings and the filters in the history.
import { expect, test, type Page } from "@playwright/test";

const saves = (page: Page) =>
  page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "set_tag").map((c) => [(c.args as { tag: string }).tag, (c.args as { on: boolean }).on]));
const history = async (page: Page, flags: string) => {
  await page.goto(`/?${flags}`);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  return page.getByRole("main");
};
const recording = async (page: Page, flags: string) => {
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  return page.getByRole("main");
};

test("a tag filters together with the other filters and the search", async ({ page }) => {
  const main = await history(page, "tags=1");
  const cards = main.locator(".group");
  await expect(cards).toHaveCount(3);
  const tag = main.getByRole("button", { name: "Client A", exact: true });
  await tag.click();
  await expect(cards).toHaveCount(2);
  await main.getByRole("button", { name: "Not transcribed" }).click();
  await expect(cards.filter({ hasText: "Weekly product sync" })).toHaveCount(0);
  await main.getByRole("button", { name: "All", exact: true }).click();
  await main.getByRole("textbox").fill("Interview");
  await expect(cards).toHaveCount(1);
  // The words are in a recording that the filter hides.
  await main.getByRole("button", { name: "Weekly", exact: true }).click();
  await expect(main.getByText("No recordings match this filter")).toBeVisible();
  await main.getByRole("textbox").fill("zzz");
  await expect(main.getByText("No results for “zzz”")).toBeVisible();
  await tag.click();
  await main.getByRole("button", { name: "Clear search" }).click();
  await tag.click();
  await expect(cards).toHaveCount(3);
});

test("many tags wait behind a button", async ({ page }) => {
  const main = await history(page, "tags=many");
  const tags = main.getByRole("group", { name: "Tags" }).getByRole("button");
  await expect(tags).toHaveCount(13);
  await expect(tags.first()).toHaveText("Client A");
  await main.getByRole("button", { name: "2 more" }).click();
  await expect(tags).toHaveCount(14);
});

test("a tag in use is put on and taken off with a click", async ({ page }) => {
  const main = await recording(page, "tags=1");
  await main.getByRole("button", { name: "Tags: Client A, Weekly" }).click();
  const chip = main.getByRole("group", { name: "Tags" }).getByRole("button", { name: "Weekly", exact: true });
  await chip.click();
  await expect(main.getByRole("button", { name: "Tags: Client A", exact: true })).toBeVisible();
  // Typed in other capitals it is the same tag.
  await main.getByRole("textbox", { name: "New tag" }).fill("#client a");
  await page.keyboard.press("Enter");
  await expect(main.getByRole("textbox", { name: "New tag" })).toHaveValue("");
  await expect(main.getByRole("button", { name: "Tags: Client A", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(main.getByRole("textbox", { name: "New tag" })).toHaveCount(0);
  expect(await saves(page)).toEqual([["Weekly", false], ["#client a", true]]);
});

test("a refused tag stays in the field", async ({ page }) => {
  const main = await recording(page, "");
  await main.getByRole("button", { name: "Add tags" }).click();
  const field = main.getByRole("textbox", { name: "New tag" });
  await field.fill("x".repeat(31));
  await field.press("Enter");
  await expect(page.getByText("A tag can have up to 30 characters")).toBeVisible();
  await expect(field).toHaveValue("x".repeat(31));
  await expect(main.getByRole("button", { name: "Add tags" })).toBeVisible();
});

test("the exported Markdown has the tags", async ({ page }) => {
  const main = await recording(page, "tags=1&folder=1");
  await main.getByRole("button", { name: "Create minutes" }).click();
  const content = () =>
    page.evaluate(() => (window.__e2e!.calls.find((c) => c.cmd === "save_minutes_file")?.args as { content?: string })?.content ?? "");
  await expect.poll(content).toContain('tags: [mojiroku, meeting, "Client-A", "Weekly"]');
});

test("a tag goes on all chosen recordings and comes off all of them", async ({ page }) => {
  const main = await history(page, "tags=1");
  await main.getByRole("button", { name: "Select" }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Tags", exact: true }).click();
  const chip = main.getByRole("group", { name: "Tags" }).last().getByRole("button", { name: "Client A", exact: true });
  // Two of the three have it: the click gives it to the third.
  await expect(chip).toHaveAttribute("aria-pressed", "mixed");
  await chip.click();
  await expect(chip).toHaveAttribute("aria-pressed", "true");
  await expect(main.getByText("#Client A")).toHaveCount(3);
  await chip.click();
  await expect(main.getByText("#Client A")).toHaveCount(0);
  await expect(main.getByText("#Weekly")).toHaveCount(1);
  // Escape closes the tags, then leaves the choice.
  await page.keyboard.press("Escape");
  await expect(main.getByRole("textbox", { name: "New tag" })).toHaveCount(0);
  await expect(main.getByText("3 selected")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(main.getByRole("button", { name: "Select" })).toBeVisible();
});

test("a tag that only some of the chosen recordings have comes off without going on the others", async ({ page }) => {
  const main = await history(page, "tags=1");
  await main.getByRole("button", { name: "Select" }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Tags", exact: true }).click();
  await main.getByRole("button", { name: "Take off Client A" }).click();
  await expect(main.getByText("#Client A")).toHaveCount(0);
  await expect(main.getByText("#Weekly")).toHaveCount(1);
  expect((await saves(page)).every(([name, on]) => name === "Client A" && on === false)).toBe(true);
});

test("a recording with ten tags is named as left out", async ({ page }) => {
  const main = await history(page, "tags=many");
  await main.getByRole("button", { name: "Select" }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Tags", exact: true }).click();
  await main.getByRole("textbox", { name: "New tag" }).fill("New one");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Couldn't change the tags of 1 recording. First reason: ")).toBeVisible();
  await expect(main.getByText("#New one")).toHaveCount(2);
});

test("the next tag stays in the field while one is being saved", async ({ page }) => {
  const main = await recording(page, "slowtag=1");
  await main.getByRole("button", { name: "Add tags" }).click();
  const field = main.getByRole("textbox", { name: "New tag" });
  await field.fill("Client A");
  await field.press("Enter");
  await expect.poll(async () => (await saves(page)).length).toBe(1);
  await field.fill("Weekly");
  await page.evaluate(() => window.__e2e!.emit("e2e://tagged", null));
  await expect(main.getByRole("button", { name: "Tags: Client A" })).toBeVisible();
  await expect(field).toHaveValue("Weekly");
});

test("tagging several recordings says once that the folder is gone", async ({ page }) => {
  const main = await history(page, "tags=1&minutes=2&folder=gone");
  await main.getByRole("button", { name: "Select" }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Tags", exact: true }).click();
  await main.getByRole("textbox", { name: "New tag" }).fill("New one");
  await page.keyboard.press("Enter");
  await expect(main.getByText("#New one")).toHaveCount(3);
  const tried = () => page.evaluate(() => window.__e2e!.calls.filter((c) => c.cmd === "save_minutes_file").map((c) => (c.args as { recordingId: string }).recordingId));
  await expect.poll(async () => (await tried()).sort()).toEqual(["rec-1", "rec-2"]);
  await expect(page.getByText("Couldn't save the minutes to the folder")).toHaveCount(1);
  // Each file was owed before the next recording got its tag.
  const order = await page.evaluate(() => window.__e2e!.calls.map((c) => c.cmd).filter((c) => c === "set_tag" || c === "owe_minutes_file"));
  expect(order.slice(0, 6)).toEqual(["set_tag", "owe_minutes_file", "set_tag", "owe_minutes_file", "set_tag", "owe_minutes_file"]);
});

test("the tag of the filter can be replaced by another one", async ({ page }) => {
  const main = await history(page, "tags=many");
  const cards = main.locator(".group");
  await main.getByRole("button", { name: "Client A", exact: true }).click();
  await main.getByRole("button", { name: "Select" }).click();
  await main.getByRole("checkbox", { name: "Weekly product sync" }).check();
  await main.getByRole("button", { name: "Tags", exact: true }).click();
  const chip = main.getByRole("group", { name: "Tags" }).last().getByRole("button", { name: "Client A", exact: true });
  await chip.click();
  await expect(chip).toHaveAttribute("aria-pressed", "false");
  // It stays chosen and in sight until the choosing ends.
  await expect(main.getByText("1 selected")).toBeVisible();
  await expect(cards).toHaveCount(2);
  await main.getByRole("textbox", { name: "New tag" }).fill("Client B");
  await page.keyboard.press("Enter");
  await expect(main.getByText("#Client B")).toHaveCount(1);
  // The press closes the tags, and the click still arrives.
  await main.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(main.getByRole("textbox", { name: "New tag" })).toHaveCount(0);
  const question = page.getByRole("dialog");
  await expect(question).toBeVisible();
  await question.getByRole("button", { name: "Keep" }).click();
  await expect(main.getByText("1 selected")).toBeVisible();
  await main.getByRole("button", { name: "Done" }).click();
  await expect(cards).toHaveCount(1);
});

test("a filter whose tag is gone does not come back by itself", async ({ page }) => {
  const main = await history(page, "tags=1");
  const cards = main.locator(".group");
  await main.getByRole("button", { name: "Client A", exact: true }).click();
  await main.getByRole("button", { name: "Select" }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Tags", exact: true }).click();
  const chip = main.getByRole("group", { name: "Tags" }).last().getByRole("button", { name: "Client A", exact: true });
  await chip.click();
  await expect(cards).toHaveCount(3);
  await expect(main.getByText("2 selected")).toBeVisible();
  await main.getByRole("textbox", { name: "New tag" }).fill("Client A");
  await page.keyboard.press("Enter");
  await expect(main.getByText("#Client A")).toHaveCount(2);
  await expect(cards).toHaveCount(3);
});

test("the speaker library opens the history of one person, until the filter is clicked away", async ({ page }) => {
  await page.goto("/?tags=1");
  const nav = page.getByRole("navigation");
  const main = page.getByRole("main");
  const cards = main.locator(".group");
  const filter = main.getByRole("button", { name: "Showing only recordings with Alex" });
  const open = async () => {
    await nav.getByRole("button", { name: "Speaker library" }).click();
    await main.getByRole("button", { name: "Show the recordings with Alex" }).click();
  };
  await open();
  await expect(cards).toHaveCount(2);
  // Together with a search and a tag.
  await main.getByRole("textbox").fill("Interview");
  await expect(cards).toHaveCount(1);
  await main.getByRole("button", { name: "Clear search" }).click();
  await main.getByRole("button", { name: "Weekly", exact: true }).click();
  await expect(cards).toHaveCount(1);
  await main.getByRole("button", { name: "Weekly", exact: true }).click();
  await filter.click();
  await expect(cards).toHaveCount(3);
  await expect(filter).toHaveCount(0);
  // History in the sidebar is the whole history.
  await open();
  await expect(cards).toHaveCount(2);
  await nav.getByRole("button", { name: "History" }).click();
  await expect(cards).toHaveCount(3);
});
