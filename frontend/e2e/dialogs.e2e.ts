// The keyboard in dialogs.
import { expect, test } from "@playwright/test";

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
