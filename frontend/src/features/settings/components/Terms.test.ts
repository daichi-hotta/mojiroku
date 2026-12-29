import { describe, expect, it } from "vitest";
import { termsMayBeCut, withRestored } from "./Terms";

describe("termsMayBeCut", () => {
  it("counts the UTF-8 bytes of the terms and the separators of the transcription language", () => {
    // 223 bytes exactly: nothing can be left out.
    expect(termsMayBeCut(["x".repeat(223)], "en")).toBe(false);
    expect(termsMayBeCut(["x".repeat(224)], "en")).toBe(true);
    // "x".repeat(110) twice with ", " is 222 bytes; with "、" (3 bytes) it is 223.
    expect(termsMayBeCut(["x".repeat(110), "y".repeat(110)], "en")).toBe(false);
    expect(termsMayBeCut(["x".repeat(110), "y".repeat(111)], "ja")).toBe(true);
    // A kana is 3 bytes: 74 of them are 222 bytes, 75 are 225.
    expect(termsMayBeCut(["あ".repeat(74)], "ja")).toBe(false);
    expect(termsMayBeCut(["あ".repeat(75)], "ja")).toBe(true);
    expect(termsMayBeCut([], "ja")).toBe(false);
  });
});

describe("withRestored", () => {
  const terms = (n: number, name = "t") => Array.from({ length: n }, (_, i) => `${name}${i}`);
  it("keeps the terms on the screen and adds the others", () => {
    expect(withRestored(["a", "b"], ["b", "c"])).toEqual(["a", "b", "c"]);
  });
  it("refuses more than Rust would save", () => {
    expect(withRestored(terms(60), terms(40, "u"))).toHaveLength(100);
    expect(withRestored(terms(60), terms(41, "u"))).toBeNull();
    expect(withRestored(terms(100), terms(100))).toHaveLength(100);
  });
});
