// Dictation and the keys for a recording, with the keys and words of Windows.
import { expect, test, type Page } from "@playwright/test";

const open = async (page: Page, view: string, flags = "") => {
  // The app asks for the system while it loads, before the fake backend is there.
  await page.addInitScript(() => {
    Object.assign(window, { __TAURI_OS_PLUGIN_INTERNALS__: { platform: "windows" } });
  });
  await page.goto(`/?windows=1${flags}`);
  await page.locator(`nav >> role=button[name="${view}"]`).click();
};
const labels = (page: Page, list: string) =>
  page.getByRole("combobox", { name: list }).locator("option").allTextContents();

test("dictation names the right Ctrl key and offers keys of a PC", async ({ page }) => {
  await open(page, "Dictation", "&dictation=1&allowed=1");
  await expect(page.getByText("Right Ctrl").first()).toBeVisible();
  await page.getByRole("main").getByRole("button", { name: "Settings" }).click();
  expect(await labels(page, "Keys to press")).toEqual([
    "Right Ctrl",
    "Right Alt",
    "Ctrl+Alt+Space",
    "Ctrl+Alt+D",
    "Alt+Shift+D",
    "Other keys…",
  ]);
});

test("one key alone can be pressed to choose it", async ({ page }) => {
  await open(page, "Dictation", "&dictation=1&allowed=1");
  await page.getByRole("main").getByRole("button", { name: "Settings" }).click();
  const list = page.getByRole("combobox", { name: "Keys to press" });
  await list.selectOption("other");
  await expect(page.getByText(/a combination such as Ctrl\+Alt\+K/)).toBeVisible();
  // Held for a while, so that it repeats.
  await page.keyboard.down("AltRight");
  await page.keyboard.down("AltRight");
  await page.keyboard.up("AltRight");
  await expect(list).toHaveValue("AltRight");
});

test("the right Alt key can be chosen again, and a key of the app in front cannot", async ({ page }) => {
  await open(page, "Dictation", "&dictation=1&allowed=1");
  await page.getByRole("main").getByRole("button", { name: "Settings" }).click();
  const list = page.getByRole("combobox", { name: "Keys to press" });
  await list.selectOption("other");
  await page.keyboard.down("AltRight");
  // Rust presses a key without a name, so that Alt opens no menu.
  await page.evaluate(() => window.dispatchEvent(new KeyboardEvent("keydown", { code: "", altKey: true })));
  await page.keyboard.up("AltRight");
  await expect(list).toHaveValue("AltRight");

  await list.selectOption("other");
  await page.keyboard.press("Control+KeyC");
  await expect(page.getByText(/Choose a combination with/)).toBeVisible();
  await expect(list).toHaveValue("AltRight");
});

test("a missing permission for the microphone names the settings of Windows", async ({ page }) => {
  await open(page, "Dictation", "&dictation=1&allowed=1&nomic=1");
  await expect(page.getByText(/settings of Windows, under Privacy & security > Microphone/)).toBeVisible();
});

test("the settings offer keys for a recording", async ({ page }) => {
  await open(page, "Settings");
  expect(await labels(page, "Keys to start and stop a recording")).toEqual([
    "None",
    "Ctrl+Alt+R",
    "Alt+Shift+R",
    "Other keys…",
  ]);
});
