import { describe, expect, it, vi } from "vitest";
import type { Segment } from "@/lib/types";
import { isRemoving, onPassageSettled, passageBetween, passageSettled, passageStarted, sameLines, watchRemoving, withoutPassage } from "./passage";

const lines = (...times: [number, number][]): Segment[] =>
  times.map(([start_ms, end_ms], idx) => ({ idx, start_ms, end_ms, text: `line ${idx}`, speaker_id: null }));
const range = (segments: Segment[], a: number, b: number) => {
  const p = passageBetween(segments, a, b)!;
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
    expect(range(all, 0, 1)).toEqual([[0, 1], 0, null]);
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
    expect(range(all, 1, 1)).toEqual([[1, 2], 1000, null]);
  });

  it("leaves the other lines with new numbers", () => {
    const all = lines([0, 1000], [1000, 1000], [2000, 3000]);
    const left = withoutPassage(all, passageBetween(all, 1, 1)!);
    expect(left.map((l) => [l.idx, l.text])).toEqual([[0, "line 0"], [1, "line 2"]]);
    expect(withoutPassage(all, passageBetween(all, 1, 2)!).map((l) => l.text)).toEqual(["line 0"]);
  });

  it("is nothing without the line", () => {
    expect(passageBetween(lines([0, 1]), 5, 5)).toBeNull();
  });
});

it("knows the same lines again", () => {
  const all = lines([0, 1000], [1000, 2000]);
  expect(sameLines(all, lines([0, 1000], [1000, 2000]))).toBe(true);
  expect(sameLines(all, lines([0, 1000]))).toBe(false);
  expect(sameLines(all, lines([0, 1000], [1000, 2500]))).toBe(false);
});

it("knows from which recording something is being removed", () => {
  const changed = vi.fn();
  const stop = watchRemoving(changed);
  passageStarted("r");
  expect([isRemoving("r"), isRemoving("x")]).toEqual([true, false]);
  passageSettled("r", null);
  expect(isRemoving("r")).toBe(false);
  stop();
  expect(changed).toHaveBeenCalledTimes(2);
});

it("tells every open page of the recording", () => {
  const [a, b, other] = [vi.fn(), vi.fn(), vi.fn()];
  const stop = onPassageSettled("r", a);
  onPassageSettled("r", b)();
  onPassageSettled("x", other);
  passageSettled("r", null);
  stop();
  passageSettled("r", null);
  expect([a, b, other].map((fn) => fn.mock.calls.length)).toEqual([1, 0, 0]);
});
