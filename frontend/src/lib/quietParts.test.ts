import { describe, expect, it } from "vitest";
import { afterQuiet, quietParts, stepOver } from "./quietParts";

const line = (start_ms: number, end_ms: number) => ({ start_ms, end_ms });

describe("quietParts", () => {
  it("finds long pauses before and between lines, but not after the last one", () => {
    expect(quietParts([line(10_000, 12_000), line(14_000, 20_000), line(60_000, 61_000)])).toEqual([
      { from: 0, to: 9_500 },
      { from: 20_500, to: 59_500 },
    ]);
  });
  it("counts a line that another one talks over, in any order", () => {
    expect(quietParts([line(2_000, 3_000), line(0, 30_000), line(31_000, 32_000)])).toEqual([]);
  });
  it("has nothing to jump over without lines", () => {
    expect(quietParts([])).toEqual([]);
  });
});

describe("afterQuiet", () => {
  const parts = [{ from: 20_500, to: 59_500 }];
  it("leads out of a quiet part and leaves the rest alone", () => {
    expect(afterQuiet(parts, 20_499)).toBeNull();
    expect(afterQuiet(parts, 20_500)).toBe(59_500);
    expect(afterQuiet(parts, 59_500)).toBeNull();
  });
  it("does not send a player again that landed a little early", () => {
    expect(afterQuiet(parts, 59_490)).toBeNull();
  });
});

describe("stepOver", () => {
  const parts = [
    { from: 0, to: 5_000 },
    { from: 20_000, to: 60_000 },
  ];
  it("reaches what is before a quiet part", () => {
    expect(stepOver(parts, 62_000, -15_000)).toBe(7_000);
    expect(stepOver(parts, 60_000, -5_000)).toBe(15_000);
    // From inside of one, after a click on the bar while paused.
    expect(stepOver(parts, 40_000, -5_000)).toBe(15_000);
  });
  it("goes forward by what can be heard", () => {
    expect(stepOver(parts, 10_000, 15_000)).toBe(65_000);
    expect(stepOver(parts, 40_000, 5_000)).toBe(65_000);
  });
  it("is a plain step where nothing is quiet, and stops at the start", () => {
    expect(stepOver([], 20_000, -15_000)).toBe(5_000);
    expect(stepOver(parts, 80_000, 15_000)).toBe(95_000);
    expect(stepOver([], 5_000, -15_000)).toBe(0);
  });
});
