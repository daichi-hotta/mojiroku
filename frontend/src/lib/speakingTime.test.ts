import { describe, expect, it } from "vitest";
import { speakingTimes } from "./speakingTime";

const line = (speaker_id: string | null, start_ms: number, end_ms: number) => ({ speaker_id, start_ms, end_ms });

describe("speakingTimes", () => {
  it("adds up the lines of each speaker, the longest first", () => {
    expect(speakingTimes([line("a", 0, 1000), line("b", 1000, 4000), line(null, 4000, 9000)])).toEqual([
      { speakerId: "b", ms: 3000, percent: 75 },
      { speakerId: "a", ms: 1000, percent: 25 },
    ]);
  });

  it("counts lines of one speaker that overlap once, and two speakers at the same time for both", () => {
    const times = speakingTimes([line("a", 0, 3000), line("a", 1000, 2000), line("a", 2000, 4000), line("b", 0, 4000)]);
    expect(times.map((t) => [t.speakerId, t.ms])).toEqual([["a", 4000], ["b", 4000]]);
  });

  it("gives whole percents that are 100 together", () => {
    const times = speakingTimes([line("a", 0, 1000), line("b", 1000, 2000), line("c", 2000, 3000)]);
    expect(times.map((t) => t.percent)).toEqual([34, 33, 33]);
  });

  it("has nothing to say without lines that take time", () => {
    expect(speakingTimes([])).toEqual([]);
    expect(speakingTimes([line("a", 1000, 1000)])).toEqual([]);
  });
});
