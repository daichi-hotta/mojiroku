// The history of one month.
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

const history = async (page: Page, flags = "") => {
  // "This week" and the year of a date are counted from the date of the test data.
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(`/?${flags}`);
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  return page.getByRole("main");
};

test("a month filters together with the search and gives way to this week", async ({ page }) => {
  const main = await history(page, "months=1");
  const cards = main.locator(".group");
  const month = main.getByRole("combobox", { name: "Filter by month" });
  await expect(cards).toHaveCount(3);
  await expect(month.getByRole("option")).toHaveText(["All months", "December 2026", "October 2026", "November 2025"]);
  // A recording of another year shows its year.
  await expect(cards.filter({ hasText: "Lecture audio" })).toContainText("2025");
  await expect(cards.filter({ hasText: "Interview notes" })).not.toContainText("2026");

  await month.selectOption("2026-10");
  await expect(cards).toHaveCount(1);
  await main.getByRole("textbox").fill("Lecture");
  await expect(main.getByText("No recordings match this filter")).toBeVisible();
  await main.getByRole("button", { name: "Clear search" }).click();
  await expect(cards).toHaveCount(1);

  await main.getByRole("button", { name: "This week" }).click();
  await expect(month).toHaveValue("");
  await expect(cards).toHaveCount(1);
  await expect(cards).toContainText("Weekly product sync");
  await month.selectOption("2025-11");
  await expect(cards).toContainText("Lecture audio");
});

test("the filter ends with the last recording of the month", async ({ page }) => {
  const main = await history(page, "months=1");
  const cards = main.locator(".group");
  const month = main.getByRole("combobox", { name: "Filter by month" });
  await month.selectOption("2026-10");
  await main.getByRole("button", { name: "Select", exact: true }).click();
  await main.getByRole("button", { name: "Select all" }).click();
  await main.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(month).toHaveValue("");
  await expect(cards).toHaveCount(2);
});

test("recordings of one month need no filter", async ({ page }) => {
  const main = await history(page);
  await expect(main.locator(".group")).toHaveCount(3);
  await expect(main.getByRole("combobox")).toHaveCount(0);
});
