import { describe, expect, it } from "vitest";
import { translateError } from "@/i18n";
import ja from "@/i18n/ja";
import en from "@/i18n/en";

describe("Speaker correction errors (#19)", () => {
  // Rust core_err converts Display errors.
  const KEYS = [
    "error.speaker.unknown_for_recording",
    "error.speaker.cannot_merge",
    "error.segment.not_found",
    "error.segment.empty_text",
    "error.segment.changed",
    "error.segment.busy",
    "error.action_item.changed",
    "error.summary.changed",
    "error.summary.empty",
    "error.summary.busy",
  ];

  it("translates Japanese error keys", () => {
    for (const k of KEYS) {
      const out = translateError(k, ja);
      expect(out).not.toBe(k);
      expect(out).not.toContain("error.");
    }
  });

  it("translates English error keys", () => {
    for (const k of KEYS) {
      const out = translateError(k, en);
      expect(out).not.toBe(k);
      expect(out).not.toContain("error.");
    }
  });

  it("leaves prefixed errors untranslated when core_err is bypassed", () => {
    const withPrefix = "db error: error.segment.not_found";
    expect(translateError(withPrefix, ja)).toBe(withPrefix);
  });
});
