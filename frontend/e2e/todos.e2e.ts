// The open to-dos on Home: of one person, and as a checklist for another app.
import { expect, test } from "@playwright/test";

test("the chosen person stays, and only open to-dos are copied", async ({ page }) => {
  await page.goto("/?manytodos=1");
  const main = page.getByRole("main");
  const owner = main.getByRole("combobox", { name: "Filter by person" });
  const copied = async () => {
    await main.getByRole("button", { name: "Copy the to-dos" }).click();
    return page.evaluate(() => navigator.clipboard.readText());
  };
  await expect(owner.getByRole("option")).toHaveText(["Everyone", "Sam"]);
  // Also those behind "Show more".
  expect((await copied()).split("\n")).toHaveLength(7);

  await owner.selectOption("Sam");
  await page.reload();
  await expect(main.getByRole("heading", { name: "To-dos 1" })).toBeVisible();
  expect(await copied()).toBe("- [ ] Run the release checklist (Sam · 2026-12-11 · Weekly product sync)");

  await main.getByRole("checkbox", { name: "Run the release checklist" }).click();
  await expect(main.getByRole("heading", { name: "To-dos 0" })).toBeVisible();
  await expect(main.getByRole("button", { name: "Copy the to-dos" })).toHaveCount(0);
  // Nobody is left to filter by when Home is opened again, so all others are there.
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("button", { name: "New recording" }).click();
  await expect(main.getByRole("heading", { name: "To-dos 6" })).toBeVisible();
});
