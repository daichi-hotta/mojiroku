import { describe, expect, it } from "vitest";
import { noteTimes, timeToInsert } from "./noteTimes";

describe("noteTimes", () => {
  it("reads the times at the start of the lines", () => {
    const note = "Price\n[00:05] Ask again\n- [75:12] Long\n[1:02:03]\n  [12:34]Close";
    expect(noteTimes(note)).toEqual([
      { time: "00:05", ms: 5_000, text: "Ask again" },
      { time: "75:12", ms: 4_512_000, text: "Long" },
      { time: "1:02:03", ms: 3_723_000, text: "" },
      { time: "12:34", ms: 754_000, text: "Close" },
    ]);
  });

  it("leaves out a time of day, a time inside a line and what is no time", () => {
    expect(noteTimes("10:30 lunch\nsee [12:34]\n[12:75] x\n[1:75:00] x\n[12] x\n[]")).toEqual([]);
  });
});

describe("timeToInsert", () => {
  const insert = (note: string, cursor: number | null) => {
    const { at, text } = timeToInsert(note, cursor, 754_999);
    return note.slice(0, at) + text + note.slice(at);
  };

  it("puts the time before the line of the cursor", () => {
    expect(insert("", 0)).toBe("[12:34] ");
    expect(insert("Price", 0)).toBe("[12:34] Price");
    expect(insert("One\nTwo\nThree", 6)).toBe("One\n[12:34] Two\nThree");
    expect(insert("One\n", 4)).toBe("One\n[12:34] ");
    expect(insert("\n[00:05] Two", 0)).toBe("[12:34] \n[00:05] Two");
  });

  it("starts a new line after one that has a time already", () => {
    expect(insert("[00:05] One\nTwo", 3)).toBe("[00:05] One\n[12:34] \nTwo");
    expect(insert("[00:05] One", 11)).toBe("[00:05] One\n[12:34] ");
  });

  it("leaves the last line alone when there is no cursor", () => {
    expect(insert("", null)).toBe("[12:34] ");
    expect(insert("One\nTwo", null)).toBe("One\nTwo\n[12:34] ");
    expect(insert("One\n", null)).toBe("One\n[12:34] ");
  });
});
