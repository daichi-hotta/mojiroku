// The keyboard in dialogs.
import { expect, test } from "@playwright/test";

test("after a question from a menu, the keyboard is at the menu again", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  const menu = page.getByRole("main").getByRole("button", { name: "More" }).first();
  await menu.press("Enter");
  await page.getByRole("menuitem", { name: "Delete" }).press("Enter");
  await expect(page.getByRole("dialog")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(menu).toBeFocused();
  // Its card is gone after the deletion, so the page itself has it then.
  await menu.press("Enter");
  await page.getByRole("menuitem", { name: "Delete" }).press("Enter");
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("main").getByText("2 items")).toBeVisible();
  await expect(page.getByRole("main")).toBeFocused();
});

test("after a recording was deleted on its page, the history has the keyboard", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await page.getByRole("main").getByRole("button", { name: "More" }).press("Enter");
  await page.getByRole("menuitem", { name: "Delete", exact: true }).press("Enter");
  await page.getByRole("dialog").getByRole("button", { name: /Delete/ }).press("Enter");
  await expect(page.getByRole("heading", { name: "History" })).toBeVisible();
  await expect(page.getByRole("main")).toBeFocused();
});

test("a click beside a field does not give the focus to the page", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  await page.getByRole("main").getByRole("button", { name: "Add participants" }).click();
  await page.getByRole("combobox", { name: "Add a participant" }).fill("Ki");
  await page.getByRole("dialog", { name: "Participants" }).getByText("Participants", { exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Participants" })).toBeVisible();
});

test("only the question in front of the settings of dictation can be reached", async ({ page }) => {
  await page.goto("/?dictation=1&allowed=1&dictated=1");
  await page.getByRole("navigation").getByRole("button", { name: /^Dictation/ }).click();
  const opener = page.getByRole("main").getByRole("button", { name: "Settings", exact: true });
  await opener.click();
  const settings = page.getByRole("dialog", { name: "Dictation settings" });
  await expect(settings).toBeFocused();
  await settings.getByRole("button", { name: /^Delete the whole history/ }).click();
  const question = page.getByRole("dialog", { name: /^Delete the whole history/ });
  await expect(question).toBeFocused();
  for (let i = 0; i < 6; i++) {
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement === document.body || !!document.activeElement?.closest("[role=dialog]:not([inert])"))).toBe(true);
  }
  await page.keyboard.press("Escape");
  await expect(settings.getByRole("button", { name: /^Delete the whole history/ })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(opener).toBeFocused();
});

test("the first try of dictation has the keyboard, also when its settings were open", async ({ page }) => {
  await page.goto("/?dictation=1&macos273=1");
  await page.getByRole("navigation").getByRole("button", { name: /^Dictation/ }).click();
  const opener = page.getByRole("main").getByRole("button", { name: "Settings", exact: true });
  await opener.click();
  const settings = page.getByRole("dialog", { name: "Dictation settings" });
  await expect(settings).toBeFocused();
  // The user allows mojiroku in System Settings and comes back.
  await page.evaluate(() => (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string) => Promise<unknown> } }).__TAURI_INTERNALS__.invoke("request_dictation_access"));
  const box = page.getByRole("textbox", { name: "Try it" });
  await expect(settings).toHaveCount(0);
  await expect(box).toBeFocused();
  // The settings opened during the try do not take what was said.
  await page.keyboard.type("Hello");
  await opener.click();
  await expect(settings).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(box).toHaveValue("Hello");
});
