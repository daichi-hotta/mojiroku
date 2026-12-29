// When a corrected transcript offers new words as terms, and when it does not (Issue #625).
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

async function openTranscript(page: Page, flags = "") {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(`/?${flags}`);
  await page.getByRole("button", { name: "Weekly product sync 32 min" }).click();
  const main = page.getByRole("main");
  await main.getByRole("button", { name: "Transcript", exact: true }).click();
  const correct = async (line: string, text: string) => {
    await main.locator("li", { hasText: line }).hover();
    await main.locator("li", { hasText: line }).getByRole("button", { name: "Edit this line" }).click();
    await main.getByRole("textbox", { name: "Edit this line" }).fill(text);
    await page.keyboard.press("Enter");
    await expect(main.locator("li p", { hasText: text })).toBeVisible();
  };
  const replaceAll = async (words: string, to: string) => {
    await main.getByRole("button", { name: "Find in transcript" }).click();
    await main.getByRole("textbox", { name: "Find in transcript" }).fill(words);
    await main.getByRole("button", { name: "Replace", exact: true }).click();
    await main.getByRole("textbox", { name: "Replace with" }).fill(to);
    await main.getByRole("button", { name: "Replace all" }).click();
  };
  const offer = main.getByRole("group", { name: "Add it to the terms, and it is misheard less often" });
  // The offer comes after the settings were read, so wait before saying that there is none.
  const expectNoOffer = async () => {
    await page.waitForTimeout(300);
    await expect(offer).toHaveCount(0);
  };
  return { main, correct, replaceAll, offer, expectNoOffer };
}

test("the offer goes away with the close button, another corrected line, and the search", async ({ page }) => {
  const { main, correct, offer, expectNoOffer } = await openTranscript(page);
  await correct("QA can run", "QA can run the Tauri on Thursday.");
  await offer.getByRole("button", { name: "Close" }).click();
  await expect(offer).toHaveCount(0);
  await correct("QA can run", "QA can run the Vite on Thursday.");
  await expect(offer).toBeVisible();
  // An everyday word is not offered.
  await correct("Then we ship", "Then we ship on time.");
  await expectNoOffer();

  await correct("QA can run", "QA can run the Tauri on Thursday.");
  await expect(offer).toBeVisible();
  await main.getByRole("button", { name: "Find in transcript" }).click();
  await main.getByRole("textbox", { name: "Find in transcript" }).press("Escape");
  await expect(offer).toHaveCount(0);
});

test("Undo takes the offer after Replace all away", async ({ page }) => {
  const { replaceAll, offer, expectNoOffer } = await openTranscript(page);
  await replaceAll("checklist", "Tauri");
  await expect(offer).toBeVisible();
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect(page.getByText("Transcript restored")).toBeVisible();
  await expectNoOffer();
});

test("Replace all offers a name that starts the first line", async ({ page }) => {
  const { correct, replaceAll, offer } = await openTranscript(page);
  await correct("QA can run", "Torry can run the checklist on Thursday.");
  await correct("Then we ship", "Then we ship with Torry.");
  await replaceAll("Torry", "Tauri");
  await expect(offer.getByRole("button", { name: "Tauri" })).toBeVisible();
});

test("Replace all offers the typed name, not a longer word of an earlier line", async ({ page }) => {
  const { correct, replaceAll, offer } = await openTranscript(page);
  await correct("QA can run", "QA can run the Torry-based build on Thursday.");
  await correct("Then we ship", "Then we ship with Torry.");
  await replaceAll("Torry", "Tauri");
  await expect(offer.getByRole("button")).toHaveText(["", "Tauri"]);
});

test("a term that cannot be saved stays offered", async ({ page }) => {
  const { correct, offer } = await openTranscript(page);
  await correct("QA can run", "QA can run the Unsaveable on Thursday.");
  await offer.getByRole("button", { name: "Unsaveable" }).click();
  await expect(page.getByText("Use up to 100 terms, each up to 50 characters")).toBeVisible();
  await expect(offer).toBeVisible();
});

for (const [flag, why] of [["cohere", "the model takes no terms"], ["nosettings", "the settings cannot be read"]]) {
  test(`nothing is offered when ${why}`, async ({ page }) => {
    const { main, correct, replaceAll, expectNoOffer } = await openTranscript(page, `${flag}=1`);
    await correct("QA can run", "QA can run the Tauri on Thursday.");
    await expectNoOffer();
    await replaceAll("Friday", "Vite");
    await expect(main.locator("li p", { hasText: "Then we ship on Vite." })).toBeVisible();
    await expectNoOffer();
  });
}
