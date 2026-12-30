// The keys that start and stop a recording from any app.
import { expect, test, type Page } from "@playwright/test";

const open = async (page: Page, flags = "") => {
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: /^Settings/ }).first().click();
  return page.getByRole("combobox", { name: "Keys to start and stop a recording" });
};
const calls = (page: Page, cmd: string) =>
  page.evaluate((c) => window.__e2e!.calls.filter((call) => call.cmd === c).map((call) => call.args), cmd);
const refused = "These keys could not be used, so they start no recording. Choose others.";

test("keys that already have a purpose can be chosen, and only while they are asked for", async ({ page }) => {
  const list = await open(page);
  const press = (keys: string) => page.evaluate((k) => window.__e2e!.emit("shortcuts://pressed", k), keys);
  await list.selectOption("other");
  await expect.poll(() => calls(page, "ask_for_keys")).toContainEqual({ ask: true });
  await press("Control+Alt+KeyK");
  await expect(list).toHaveValue("Control+Alt+KeyK");
  await expect.poll(async () => (await calls(page, "ask_for_keys")).pop()).toEqual({ ask: false });
  await press("Alt+Shift+KeyR");
  await expect(list).toHaveValue("Control+Alt+KeyK");
});

test("another section takes no keys", async ({ page }) => {
  const list = await open(page);
  await list.selectOption("other");
  await expect(page.getByText(/^Press the keys you want/)).toBeVisible();
  await page.getByRole("button", { name: "Privacy", exact: true }).click();
  await expect.poll(async () => (await calls(page, "ask_for_keys")).pop()).toEqual({ ask: false });
});

test("saved keys that another app holds are named until others are chosen", async ({ page }) => {
  const list = await open(page, "recordkeystaken=1");
  await expect(page.getByText(refused)).toBeVisible();
  await list.selectOption("Control+Alt+KeyR");
  await expect(page.getByText(refused)).toHaveCount(0);
});

test("the note goes when a later save got the keys after all", async ({ page }) => {
  await open(page, "recordkeystaken=once");
  await expect(page.getByText(refused)).toBeVisible();
  await page.getByRole("switch", { name: "Prompt to record when a meeting starts" }).click();
  await expect(page.getByText(refused)).toHaveCount(0);
});

test("a change of the language gets the keys again too", async ({ page }) => {
  await open(page, "recordkeystaken=once");
  await expect(page.getByText(refused)).toBeVisible();
  await page.getByRole("combobox").filter({ hasText: "日本語" }).first().selectOption("ja");
  await expect(page.getByRole("heading", { name: "設定" }).first()).toBeVisible();
  await expect(page.getByText("このキーは使えないため、押しても録音は始まりません。ほかのキーを選んでください。")).toHaveCount(0);
});

test("a choice whose save failed goes, and a newer one stays", async ({ page }) => {
  const list = await open(page, "nosave=1");
  await list.selectOption("Control+Alt+KeyR");
  await expect(page.getByText(/no space left/)).toBeVisible();
  await expect(list).toHaveValue("");

  const again = await open(page, "nosave=once");
  await again.evaluate((select: HTMLSelectElement) => {
    for (const keys of ["Control+Alt+KeyR", "Control+Shift+KeyR"]) {
      select.value = keys;
      select.dispatchEvent(new Event("change", { bubbles: true }));
    }
  });
  await expect(page.getByText(/no space left/)).toBeVisible();
  await expect(again).toHaveValue("Control+Shift+KeyR");
});
