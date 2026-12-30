// Player volume (#470): it reaches the audio element, carries over to another recording,
// and keeps the arrow keys while the slider has the focus.
import { expect, test, type Page } from "@playwright/test";
import { E2E_NOW } from "./clock";

const audioVolume = (page: Page) =>
  page.evaluate(() => {
    const a = document.querySelector("audio");
    return a ? { volume: a.volume, muted: a.muted } : null;
  });
const position = (page: Page) => page.evaluate(() => document.querySelector("audio")?.currentTime ?? -1);

test("the player volume reaches the audio element and carries over to another recording", async ({ page }) => {
  // The smallest window (tauri.conf.json minWidth/minHeight) with the sidebar open.
  await page.setViewportSize({ width: 920, height: 600 });
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto("/?audio=1&audio2=1");
  await page.getByRole("main").locator("role=button[name=\"Weekly product sync\"]").click();

  const volume = page.getByRole("slider", { name: "Volume" });
  const mute = page.getByRole("button", { name: "Mute" });
  await expect(volume).toHaveValue("100");
  expect(await audioVolume(page)).toEqual({ volume: 1, muted: false });

  // Nothing is cut off and the position bar stays usable.
  const width = page.viewportSize()!.width;
  for (const control of [volume, mute, page.getByRole("button", { name: /^Playback speed/ })]) {
    const box = (await control.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(width);
  }
  expect((await page.getByRole("slider", { name: "Playback position" }).boundingBox())!.width).toBeGreaterThan(120);

  await volume.fill("40");
  await expect.poll(() => audioVolume(page)).toEqual({ volume: 0.4, muted: false });

  // Arrow keys on the focused slider change the volume, not the position.
  // ArrowRight would skip 15 seconds forward if the global handler also ran.
  await volume.focus();
  await page.keyboard.press("ArrowRight");
  await expect(volume).toHaveValue("45");
  await expect.poll(() => audioVolume(page)).toEqual({ volume: 0.45, muted: false });
  expect(await position(page)).toBe(0);
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowLeft");
  await expect(volume).toHaveValue("35");
  await expect.poll(() => audioVolume(page)).toEqual({ volume: 0.35, muted: false });
  expect(await position(page)).toBe(0);

  // Space on the focused slider still plays and pauses.
  const paused = () => page.evaluate(() => document.querySelector("audio")?.paused);
  await page.keyboard.press("Space");
  await expect.poll(paused).toBe(false);
  await page.keyboard.press("Space");
  await expect.poll(paused).toBe(true);
  await expect(volume).toHaveValue("35");

  await mute.click();
  await expect(mute).toHaveAttribute("aria-pressed", "true");
  expect(await audioVolume(page)).toEqual({ volume: 0.35, muted: true });
  await mute.click();
  expect(await audioVolume(page)).toEqual({ volume: 0.35, muted: false });
  // While muted the slider keeps the real volume, so a key moves from there and ends the muting.
  await mute.click();
  await expect(volume).toHaveValue("35");
  await volume.focus();
  await page.keyboard.press("ArrowRight");
  await expect(volume).toHaveValue("40");
  await expect(mute).toHaveAttribute("aria-pressed", "false");
  await expect.poll(() => audioVolume(page)).toEqual({ volume: 0.4, muted: false });
  // Moving the slider ends the muting.
  await mute.click();
  await volume.fill("50");
  await expect(mute).toHaveAttribute("aria-pressed", "false");
  expect(await audioVolume(page)).toEqual({ volume: 0.5, muted: false });
  // At 0 the button shows silence and brings back the last audible volume.
  await volume.fill("0");
  await expect(mute).toHaveAttribute("aria-pressed", "true");
  await mute.click();
  await expect(volume).toHaveValue("50");
  await expect(mute).toHaveAttribute("aria-pressed", "false");
  expect(await audioVolume(page)).toEqual({ volume: 0.5, muted: false });
  // Stepping down to 0 with the keys does not save the steps on the way.
  await volume.focus();
  for (let i = 0; i < 10; i++) await page.keyboard.press("ArrowLeft");
  await expect(volume).toHaveValue("0");
  await mute.click();
  await expect(volume).toHaveValue("50");
  expect(await audioVolume(page)).toEqual({ volume: 0.5, muted: false });
  await mute.click();

  // Another recording keeps the volume but not the muting.
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("main").locator("role=button[name=\"Interview notes\"]").click();
  await expect(page.getByRole("heading", { name: "Interview notes" })).toBeVisible();
  await expect(page.getByRole("slider", { name: "Volume" })).toHaveValue("50");
  await expect.poll(() => audioVolume(page)).toEqual({ volume: 0.5, muted: false });
  await expect(page.getByRole("button", { name: "Mute" })).toHaveAttribute("aria-pressed", "false");

  // A volume saved at 0 still lets the button bring back the earlier level in another recording.
  await page.getByRole("slider", { name: "Volume" }).fill("0");
  await page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  await page.getByRole("main").locator("role=button[name=\"Weekly product sync\"]").click();
  await expect(page.getByRole("slider", { name: "Volume" })).toHaveValue("0");
  await page.getByRole("button", { name: "Mute" }).click();
  await expect(page.getByRole("slider", { name: "Volume" })).toHaveValue("50");
  await expect.poll(() => audioVolume(page)).toEqual({ volume: 0.5, muted: false });
});

test("playback skips a long silence when asked to, and a step back can still pass it", async ({ page }) => {
  await page.setViewportSize({ width: 920, height: 600 });
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto("/?audio=1&pause=1");
  await page.getByRole("main").locator("role=button[name=\"Weekly product sync\"]").click();
  const skip = page.getByRole("button", { name: "Skip silence" });
  const goTo = (s: number) => page.evaluate((at) => void (document.querySelector("audio")!.currentTime = at), s);
  await expect(skip).toHaveAttribute("aria-pressed", "false");
  const box = (await page.getByRole("slider", { name: "Volume" }).boundingBox())!;
  expect(box.x + box.width).toBeLessThanOrEqual(920);
  expect((await page.getByRole("slider", { name: "Playback position" }).boundingBox())!.width).toBeGreaterThan(120);

  // Off: the silence from 9.8 to 16 seconds plays like the rest.
  await goTo(11);
  await page.getByRole("button", { name: "Play", exact: true }).click();
  await expect.poll(() => position(page)).toBeGreaterThan(11.3);
  expect(await position(page)).toBeLessThan(15);

  // On: it goes on just before the next line.
  await skip.click();
  await expect(skip).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => position(page)).toBeGreaterThanOrEqual(15.4);
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  await goTo(16);
  await page.getByRole("button", { name: "Back 15 seconds" }).click();
  // Half a second to the silence, over it, and the rest of the 15 seconds reaches the start.
  await expect.poll(() => position(page)).toBe(0);
  await goTo(10);
  await page.getByRole("button", { name: "Forward 15 seconds" }).click();
  await expect.poll(() => position(page)).toBeGreaterThan(19);

  // The choice stays for the next recording that has a silence, also after a restart.
  await page.reload();
  await page.getByRole("main").locator("role=button[name=\"Weekly product sync\"]").click();
  await expect(skip).toHaveAttribute("aria-pressed", "true");
});

test("playback goes on where it stopped, at the same speed", async ({ page }) => {
  await page.clock.setFixedTime(E2E_NOW);
  await page.goto("/?audio=long&audio2=1");
  const open = (name: string) => page.getByRole("main").locator(`role=button[name="${name}"]`).click();
  const history = () => page.getByRole("navigation").getByRole("button", { name: "History" }).click();
  const forward = page.getByRole("button", { name: "Forward 15 seconds" });
  const speed = page.getByRole("button", { name: /^Playback speed/ });
  const rate = () => page.evaluate(() => document.querySelector("audio")?.playbackRate);

  await open("Weekly product sync");
  await speed.click();
  await speed.click();
  await forward.click();
  await forward.click();
  expect(await position(page)).toBe(30);
  await history();
  // Another recording has the speed, but its own place.
  await open("Interview notes");
  await expect(speed).toHaveAccessibleName(/1\.5×/);
  await expect.poll(rate).toBe(1.5);
  expect(await position(page)).toBe(0);
  await history();
  await open("Weekly product sync");
  await expect.poll(() => position(page)).toBe(30);
  await expect(page.getByRole("slider", { name: "Playback position" })).toHaveAttribute("aria-valuenow", "25");
  // Nothing was played yet, so the note has no moment to add.
  await page.getByRole("main").getByRole("button", { name: "Note", exact: true }).click();
  await expect(page.getByRole("main").getByRole("textbox")).toBeVisible();
  await expect(page.getByRole("button", { name: "Add the time" })).toHaveCount(0);
  // Also after the end of the app.
  await page.getByRole("button", { name: "Play", exact: true }).click();
  await expect.poll(() => position(page)).toBeGreaterThan(30.5);
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  await expect(page.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  const at = await position(page);
  await page.reload();
  await open("Weekly product sync");
  await expect.poll(async () => Math.abs((await position(page)) - at)).toBeLessThan(0.1);

  // A click on a line plays that line.
  await page.getByRole("main").getByRole("button", { name: "Transcript", exact: true }).click();
  await page.getByRole("button", { name: "Play from here" }).last().click();
  await expect.poll(() => position(page)).toBeLessThan(15);
  expect(await position(page)).toBeGreaterThanOrEqual(9.8);
  await page.getByRole("button", { name: "Pause", exact: true }).click();
  // Near the end the next time starts at the beginning.
  for (let i = 0; i < 7; i++) await forward.click();
  await history();
  await open("Weekly product sync");
  await expect(speed).toBeVisible();
  await page.waitForTimeout(300);
  expect(await position(page)).toBe(0);
});
