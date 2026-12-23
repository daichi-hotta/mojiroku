// Check Rust error keys in both locales.
//
// Catch missing translations for speaker corrections and other Rust errors.
//
// Rust tests check Result values.
//
// Read keys from source so renames cannot bypass the test.
//
// Use Vite's import.meta.glob.
//
// Only literal keys can be detected.
import { describe, expect, it } from "vitest";
import en from "./en";
import ja from "./ja";

const SOURCES = import.meta.glob("../../../{crates,src-tauri}/**/*.rs", {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

const KEY_RE = /"(error\.[a-z0-9_]+(?:\.[a-z0-9_]+)+)"/g;

/** Exclude test-only keys. */
const TEST_ONLY = new Set(["error.job.boom"]);

function collectKeys(): Map<string, string> {
  const found = new Map<string, string>(); // Map each key to the first matching file.
  for (const [file, src] of Object.entries(SOURCES)) {
    for (const m of src.matchAll(KEY_RE)) {
      if (!TEST_ONLY.has(m[1]) && !found.has(m[1])) found.set(m[1], file);
    }
  }
  return found;
}

describe("Rust error keys in the translation dictionaries", () => {
  const keys = collectKeys();

  it("finds at least one key during the scan", () => {
    expect(keys.size).toBeGreaterThan(20);
  });

  it("covers all keys in both Japanese and English", () => {
    const missing: string[] = [];
    for (const [key, file] of keys) {
      const inJa = key in (ja.errors as Record<string, string>);
      const inEn = key in (en.errors as Record<string, string>);
      if (!inJa || !inEn) missing.push(`${key} (${file}) ja=${inJa} en=${inEn}`);
    }
    expect(missing).toEqual([]);
  });
});
