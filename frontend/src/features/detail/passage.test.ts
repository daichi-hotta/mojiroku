import { describe, expect, it } from "vitest";
import type { Segment } from "@/lib/types";
import { passageBetween } from "./passage";

const lines = (...times: [number, number][]): Segment[] =>
  times.map(([start_ms, end_ms], idx) => ({ idx, start_ms, end_ms, text: `line ${idx}`, speaker_id: null }));
const range = (segments: Segment[], a: number, b: number) => {
  const p = passageBetween(segments, a, b, 10_000)!;
  return [p.lines.map((l) => l.idx), p.startMs, p.endMs];
};

describe("passageBetween", () => {
  it("reaches to the lines around it, in either order", () => {
    const all = lines([1000, 2000], [2500, 3000], [3000, 4000], [4600, 5000]);
    expect(range(all, 1, 2)).toEqual([[1, 2], 2000, 4600]);
    expect(range(all, 2, 1)).toEqual([[1, 2], 2000, 4600]);
    expect(range(all, 1, 1)).toEqual([[1], 2000, 3000]);
  });

  it("reaches to the start and past the end", () => {
    const all = lines([1000, 2000], [2500, 3000]);
    expect(range(all, 0, 0)).toEqual([[0], 0, 2500]);
    expect(range(all, 0, 1)).toEqual([[0, 1], 0, 70_000]);
  });

  it("takes lines that overlap, also through one another", () => {
    const all = lines([0, 1000], [900, 2000], [1900, 3000], [3000, 4000]);
    expect(range(all, 0, 0)).toEqual([[0, 1, 2], 0, 3000]);
    // A long line around a short one.
    expect(range(lines([0, 1000], [1000, 5000], [2000, 2500], [5000, 6000]), 2, 2)).toEqual([[1, 2], 1000, 5000]);
  });

  it("counts a line without a length as a moment", () => {
    const all = lines([0, 1000], [1000, 1000], [1000, 2000]);
    expect(range(all, 0, 0)).toEqual([[0], 0, 1000]);
    expect(range(all, 1, 1)).toEqual([[1, 2], 1000, 70_000]);
  });

  it("is nothing without the line", () => {
    expect(passageBetween(lines([0, 1]), 5, 5, 0)).toBeNull();
  });
});
