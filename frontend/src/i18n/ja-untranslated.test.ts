// Catch leftover English in Japanese UI copy (#105).
import { describe, expect, it } from "vitest";
import ja from "./ja";
import en from "./en";

// Allow intentional English by key prefix.
const ALLOW: string[] = [];

function leaves(node: unknown, path: string, out: [string, string][]) {
  if (typeof node === "string") out.push([path, node]);
  else if (typeof node === "function") {
    try {
      const v = (node as (...a: unknown[]) => unknown)("x", "y", 1);
      if (typeof v === "string") out.push([path, v]);
    } catch {
      /* Skip incompatible function signatures. */
    }
  } else if (node && typeof node === "object") {
    for (const [k, v] of Object.entries(node)) leaves(v, path ? `${path}.${k}` : k, out);
  }
}

describe("ja dictionary", () => {
  it("has no untranslated English sentences", () => {
    const all: [string, string][] = [];
    leaves(ja, "", all);
    const japanese = /[぀-ヿ一-鿿]/;
    const englishWords = /\b[A-Za-z]{2,}\b(?:[\s,.'’-]+\b[A-Za-z]{2,}\b){2,}/;
    const bad = all.filter(
      ([path, v]) =>
        !japanese.test(v) && englishWords.test(v) && !ALLOW.some((a) => path.startsWith(a)),
    );
    expect(bad).toEqual([]);
  });
});

describe("dictionaries", () => {
  // Avoid shipping placeholders for unfinished features.
  it("do not advertise unfinished features", () => {
    for (const dict of [ja, en]) {
      const all: [string, string][] = [];
      leaves(dict, "", all);
      const bad = all.filter(([, v]) => /近日|準備中|coming soon|\bsoon\b/i.test(v));
      expect(bad).toEqual([]);
    }
  });
});
