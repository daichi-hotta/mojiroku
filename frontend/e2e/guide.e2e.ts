// The moving picture of how to allow mojiroku (ADR-0065): its pointer has to hit what it clicks.
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

/** How far the tip of the pointer is outside of the thing it clicks, by the name of that thing. */
const missed = (page: Page) =>
  page.evaluate(() => {
    const aimed = document.querySelector("[data-aimed]");
    if (!aimed) return null;
    const [thing, pointer, picture] = [aimed, ".guide-pointer", ".guide-picture"].map((e) =>
      (typeof e === "string" ? document.querySelector(e)! : e).getBoundingClientRect(),
    );
    // The tip is near the top left corner of the drawing.
    const [x, y] = [pointer.left + pointer.width * 0.12, pointer.top + pointer.height * 0.07];
    const outside = (at: number, from: number, to: number) => Math.max(0, from - at, at - to);
    return {
      name: aimed.getAttribute("data-target")!,
      points: Math.max(
        outside(x, thing.left, thing.right),
        outside(y, thing.top, thing.bottom),
        outside(x, picture.left, picture.right),
        outside(y, picture.top, picture.bottom),
      ),
    };
  });

const TARGETS = ["plus", "app", "override", "ok-0", "ok-1", "ok-2", "ok-3", "ok-4", "allow"];

for (const [name, url, width, height] of [
  ["on the page", "/?dictation=1&macos273=1&macja=1", 1280, 800],
  ["in the smallest window", "/?dictation=1&macos273=1", 920, 600],
  ["beside System Settings", "/?macja=1#access-guide", 316, 388],
] as const) {
  test(`the pointer of the guide hits every button ${name}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.clock.install({ time: E2E_NOW });
    await page.goto(url);
    if (!url.includes("#")) await page.locator('nav >> role=button[name="Dictation"]').click();
    await expect(page.locator(".guide-picture")).toBeVisible();
    const hit = new Set<string>();
    // A bit more than the whole picture, which lasts 17 seconds.
    for (let step = 0; step < 240; step++) {
      await page.clock.runFor(80);
      const target = await missed(page);
      if (!target) continue;
      expect(target.points, target.name).toBeLessThan(1);
      hit.add(target.name);
    }
    expect([...hit]).toEqual(TARGETS);
  });
}

test("with reduced motion the guide shows a still picture of each step", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/#access-guide");
  await expect(page.locator(".mac-menu [data-aimed]")).toBeVisible();
  const camera = () => page.locator(".guide-camera").getAttribute("style");
  const before = await camera();
  await page.waitForTimeout(400);
  expect(await camera()).toBe(before);
  await page.getByRole("button", { name: /^Step 4/ }).click();
  await expect(page.locator(".mac-sheet [data-aimed]")).toHaveText("Allow System & App Protection Override");
});

test("the guide follows reduced motion while it plays", async ({ page }) => {
  await page.goto("/#access-guide");
  const camera = () => page.locator(".guide-camera").getAttribute("style");
  const start = await camera();
  await expect.poll(camera).not.toBe(start);
  await page.emulateMedia({ reducedMotion: "reduce" });
  // Playing, the picture would aim at something else by then.
  const aimed = page.locator("[data-aimed]");
  await expect(aimed).toBeVisible();
  const still = await camera();
  await page.waitForTimeout(700);
  await expect(aimed).toBeVisible();
  expect(await camera()).toBe(still);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await expect.poll(camera).not.toBe(still);
});

for (const [name, url] of [["Japanese", "/?ja=1&macja=1#access-guide"], ["English", "/#access-guide"]]) {
  test(`every step in ${name} has room in the small window`, async ({ page }) => {
    await page.setViewportSize({ width: 316, height: 388 });
    await page.goto(url);
    const steps = page.locator("main > div:last-child button");
    await expect(steps.first()).toHaveAccessibleName(name === "Japanese" ? /^手順 1/ : /^Step 1/);
    for (let step = 0; step < 4; step++) {
      await steps.nth(step).click();
      await expect(steps.nth(step)).toHaveAttribute("aria-current", "step");
      const [text, dots] = [await page.locator("main > div > p").boundingBox(), await steps.first().boundingBox()];
      expect(text!.y + text!.height, `step ${step + 1}`).toBeLessThanOrEqual(dots!.y);
      expect(dots!.y + dots!.height).toBeLessThanOrEqual(388);
    }
  });
}
