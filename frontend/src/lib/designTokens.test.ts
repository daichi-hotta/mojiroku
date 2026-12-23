// Enforce design tokens (#104).
import { describe, expect, it } from "vitest";

const sources = import.meta.glob(["../features/**/*.tsx", "../components/*.tsx", "../App.tsx", "!../**/*.test.tsx"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

const TYPE_SCALE = new Set(["11", "12", "13", "14", "15", "18", "22"]);
// Allow oversized display digits only on the recording timer.
const SIZE_EXCEPTIONS = new Set(["58"]);

// Allow fixed colors for brand artwork.
const COLOR_EXCEPTIONS = ["components/icons.tsx"];

describe("design tokens", () => {
  it("uses only the type scale", () => {
    const bad: string[] = [];
    for (const [file, src] of Object.entries(sources)) {
      for (const m of src.matchAll(/text-\[(\d+(?:\.\d+)?)px\]/g)) {
        if (!TYPE_SCALE.has(m[1]) && !SIZE_EXCEPTIONS.has(m[1])) bad.push(`${file}: ${m[0]}`);
      }
    }
    expect(bad).toEqual([]);
  });

  it("takes colours from tokens instead of hard-coding them", () => {
    const bad: string[] = [];
    for (const [file, src] of Object.entries(sources)) {
      if (COLOR_EXCEPTIONS.some((e) => file.endsWith(e))) continue;
      // Skip source comments.
      const code = src.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
      for (const m of code.matchAll(/#[0-9a-fA-F]{6}\b|rgba?\(\s*\d/g)) {
        bad.push(`${file}: ${m[0]}`);
      }
    }
    expect(bad).toEqual([]);
  });

  it("uses the named radius tokens", () => {
    const bad: string[] = [];
    for (const [file, src] of Object.entries(sources)) {
      if (COLOR_EXCEPTIONS.some((e) => file.endsWith(e))) continue;
      for (const m of src.matchAll(/rounded-\[\d+px\]/g)) bad.push(`${file}: ${m[0]}`);
    }
    expect(bad).toEqual([]);
  });
});
