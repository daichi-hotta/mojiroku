import { describe, expect, it } from "vitest";
import { momentAt, STEPS, stepStart, stepStill, TOTAL } from "./timeline";

describe("momentAt", () => {
  it("goes through the steps and scenes in their order", () => {
    const order: string[] = [];
    for (let time = 0; time < TOTAL; time += 0.05) {
      const { step, scene, confirmed } = momentAt(time).action;
      const now = `${step} ${scene} ${confirmed}`;
      if (order[order.length - 1] !== now) order.push(now);
    }
    expect(order).toEqual([
      "0 empty 0", "0 menu 0", "1 dialog 0",
      "2 sheet 0", "2 sheet 1", "2 sheet 2", "2 sheet 3", "2 sheet 4", "3 sheet 5",
      "3 confirm 5", "3 done 5",
    ]);
  });

  it("knows how much of an action and of its step is over", () => {
    expect(momentAt(0)).toMatchObject({ progress: 0, stepProgress: 0 });
    for (let step = 0; step < STEPS; step++) {
      expect(momentAt(stepStart(step))).toMatchObject({ action: { step }, stepProgress: 0 });
      expect(momentAt(stepStill(step))).toMatchObject({ action: { step, kind: "aim" } });
    }
    expect(momentAt(TOTAL)).toMatchObject({ stepProgress: 1, action: { scene: "done" } });
  });
});
