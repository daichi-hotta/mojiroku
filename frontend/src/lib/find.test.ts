import { describe, expect, it } from "vitest";
import { linesWith, replaceEdits } from "./find";

const lines = (...texts: string[]) => texts.map((text, idx) => ({ idx, start_ms: idx, end_ms: idx + 1, text, speaker_id: null }));
const replaced = (text: string, words: string, to: string) => replaceEdits(lines(text), words, to)[0]?.after;

describe("replaceEdits (#621)", () => {
  it("replaces several places in a line and leaves other lines out", () => {
    expect(replaceEdits(lines("Aya met Aya.", "Nobody", "Ask Aya"), "Aya", "Maya")).toEqual([
      { idx: 0, before: "Aya met Aya.", after: "Maya met Maya." },
      { idx: 2, before: "Ask Aya", after: "Ask Maya" },
    ]);
    expect(replaced("堀田さんと堀田さん", "堀田", "掘田")).toBe("掘田さんと掘田さん");
  });

  it("ignores letter case, as the search does, and can change only the case", () => {
    expect(linesWith(lines("One", "two", "none"), " ONE ")).toEqual([0, 2]);
    expect(replaced("BETA, beta, Beta", "beta", "Gamma")).toBe("Gamma, Gamma, Gamma");
    expect(replaceEdits(lines("beta", "Beta"), "beta", "Beta")).toEqual([{ idx: 0, before: "beta", after: "Beta" }]);
    expect(replaced("github, Github, GitHub", "GitHub", "GitHub")).toBe("GitHub, GitHub, GitHub");
    // "İ" is longer in lower case.
    expect(replaced("İİ Beta!", "beta", "Gamma")).toBe("İİ Gamma!");
  });

  it("takes signs in both fields as plain text", () => {
    expect(replaced("a.b axb", "a.b", "$& $1")).toBe("$& $1 axb");
    expect(replaced("2*3 $5", "*", ".")).toBe("2.3 $5");
    expect(replaced("2*3 $5", "$", "\\")).toBe("2*3 \\5");
    const signs = "^$\\.*+?()[]{}|/-#&,";
    expect(replaced(`a${signs}b`, signs, "x")).toBe("axb");
  });

  it("changes nothing without a match or a new text", () => {
    for (const [words, to] of [["x", "y"], [" ", "y"], ["Beta", "  "], ["beta ", "Beta"]])
      expect(replaceEdits(lines("Beta"), words, to)).toEqual([]);
  });
});
