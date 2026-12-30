import { describe, expect, it } from "vitest";
import { distinctColors, speakingTimes } from "./speakingTime";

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

describe("distinctColors", () => {
  it("moves the user off the colour of a detected speaker", () => {
    const colors = distinctColors(["self", "S1", "S2", "S3"]);
    expect([colors.get("S1"), colors.get("S2"), colors.get("S3")]).toEqual([0, 1, 2]);
    expect(colors.get("self")).toBe(3);
    expect(distinctColors(["self", "S1"]).get("self")).toBe(2);
  });
  it("moves only speakers whose own colour is taken", () => {
    const colors = distinctColors(["S9", "S1", "S2"]);
    expect([colors.get("S1"), colors.get("S2"), colors.get("S9")]).toEqual([0, 1, 2]);
  });
  it("gives colours twice only when there are more people than colours", () => {
    const ids = Array.from({ length: 9 }, (_, i) => `S${i + 1}`);
    expect(new Set(distinctColors(ids.slice(0, 8)).values()).size).toBe(8);
    expect(distinctColors(ids).size).toBe(9);
  });
});
