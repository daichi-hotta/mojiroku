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
  await expect(owner.getByRole("option")).toHaveText(["Everyone", "Sam", "Me"]);
  // Also those behind "Show more".
  expect((await copied()).split("\n")).toHaveLength(7);

  await owner.selectOption("Sam");
  await expect(main.getByRole("heading", { name: "To-dos 3" })).toBeVisible();
  expect((await copied()).split("\n")).toContain("- [ ] Run the release checklist (Sam · 2026-12-11 · Weekly product sync)");

  // "Speaker 2" is somebody else in every recording, so nobody can choose that one. The minutes do not say
  // whose the others are.
  await owner.selectOption("Me");
  expect(await copied()).toBe("- [ ] Follow-up 1 (Me, SAM · Interview notes)\n- [ ] Follow-up 3 (Everyone · Interview notes)");
  await main.getByRole("button", { name: "Show 4 more without a clear owner" }).click();
  await main.getByRole("checkbox", { name: "Follow-up 2" }).click();
  expect((await copied()).split("\n")).toHaveLength(5);

  // The own list stays chosen, also with nothing in it. One of others is not kept.
  await page.reload();
  await expect(owner).toHaveValue("self");
  await main.getByRole("checkbox", { name: "Follow-up 1" }).click();
  await main.getByRole("checkbox", { name: "Follow-up 3" }).click();
  await expect(main.getByRole("button", { name: "Copy the to-dos" })).toHaveCount(0);
  const homeAgain = async () => {
    await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
    await page.getByRole("button", { name: "New recording" }).click();
  };
  await homeAgain();
  await expect(main.getByText("This person has no open to-dos.")).toBeVisible();
  await expect(main.getByRole("button", { name: /without a clear owner/ })).toBeVisible();
  await owner.selectOption("Sam");
  await homeAgain();
  await expect(owner).toHaveValue("");
});
