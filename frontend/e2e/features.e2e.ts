// Browser E2E driven by e2e/feature-map.json (Issue #172). One test per feature, plus one
// screenshot per screen in light and dark appearance. Run with `npm run e2e` in frontend/.
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";
import { featureMap, type Screen, type Step } from "./featureMap";

const screens = new Map(featureMap.screens.map((s) => [s.id, s]));
const calls = (page: Page) => page.evaluate(() => window.__e2e!.calls.map((c) => c.cmd));

async function run(page: Page, step: Step) {
  if ("click" in step) {
    await page.locator(step.click).click();
  } else if ("dblclick" in step) {
    await page.locator(step.dblclick).dblclick();
  } else if ("fill" in step) {
    const box = page.locator(step.fill);
    await box.fill(step.value);
    if (step.press) await box.press(step.press);
  } else if ("select" in step) {
    await page.locator(step.select).selectOption(step.value);
  } else if ("press" in step) {
    await page.keyboard.press(step.press);
  } else if ("called" in step) {
    await expect.poll(() => calls(page), { message: `${step.called} was called` }).toContain(step.called);
  } else if ("settle" in step) {
    // An `emit` returns before React renders its update; `absent` would otherwise pass at once.
    await page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(null)))),
    );
  } else {
    await page.evaluate(({ event, payload }) => window.__e2e!.emit(event, payload), {
      event: step.emit,
      payload: step.payload,
    });
  }
}

async function open(page: Page, screen: Screen) {
  // Date.now() and new Date() return E2E_NOW; timers still run.
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto(screen.url ?? "/");
  await expect(page.getByRole("main")).toBeVisible();
  for (const step of screen.open ?? []) await run(page, step);
}

const argsOf = (page: Page, cmd: string) =>
  page.evaluate((cmd) => window.__e2e!.calls.filter((c) => c.cmd === cmd).map((c) => c.args), cmd);
const unhandled = (page: Page) => page.evaluate(() => window.__e2e!.unhandled);

test.describe("features", () => {
  for (const feature of featureMap.features) {
    test(`${feature.id}: ${feature.action}`, async ({ page }) => {
      const screen = screens.get(feature.screen);
      expect(screen, `screen ${feature.screen}`).toBeDefined();
      await open(page, screen!);
      // Only calls made by the feature's own steps count, not those made while opening.
      const before = feature.steps.length > 0 ? (await calls(page)).length : 0;
      for (const step of feature.steps) await run(page, step);
      for (const command of feature.commands) {
        await expect
          .poll(async () => (await calls(page)).slice(before), { message: `${command} was called` })
          .toContain(command);
      }
      for (const [command, args] of Object.entries(feature.args ?? {})) {
        await expect
          .poll(async () => (await argsOf(page, command)).pop(), { message: `${command} arguments` })
          .toMatchObject(args);
      }
      for (const selector of feature.expect ?? []) {
        await expect(page.locator(selector).first()).toBeVisible();
      }
      for (const selector of feature.absent ?? []) {
        await expect(page.locator(selector)).toHaveCount(0);
      }
      const made = (await calls(page)).slice(before);
      for (const command of feature.notCommands ?? []) {
        expect(made, `${command} was not called`).not.toContain(command);
      }
      expect(await unhandled(page), "commands without a fake handler").toEqual([]);
    });
  }
});

test.describe("screens", () => {
  for (const screen of featureMap.screens.filter((s) => !s.unreachable)) {
    test(`screenshot ${screen.id}`, async ({ page }, info) => {
      await open(page, screen);
      // Let fonts, transitions and async loads settle so screenshots are stable.
      await page.waitForLoadState("networkidle");
      await page.waitForTimeout(300);
      await page.screenshot({ path: `${info.project.testDir}/screenshots/${info.project.name}/${screen.id}.png` });
      expect(await unhandled(page), "commands without a fake handler").toEqual([]);
    });
  }
});
