// Translate Rust errors.
import { describe, expect, it } from "vitest";
import { translateError } from "./index";
import ja from "./ja";
import en from "./en";

describe("translateError", () => {
  it("translates known keys into the app language", () => {
    expect(translateError("error.mic.busy", ja)).toBe("すでに録音中です");
    expect(translateError("error.mic.busy", en)).toBe("Already recording");
  });

  it("appends details in parentheses", () => {
    expect(translateError("error.mic.input_config: BuildStreamError", ja)).toBe(
      `${ja.errors["error.mic.input_config"]} (BuildStreamError)`,
    );
    // Split only at the first delimiter, preserving details.
    expect(translateError("error.summarize.sidecar_failed: ggml: out of memory", en)).toBe(
      `${en.errors["error.summarize.sidecar_failed"]} (ggml: out of memory)`,
    );
  });

  it("preserves unknown keys, strings and Error objects", () => {
    expect(translateError("unexpected panic: oh no", ja)).toBe("unexpected panic: oh no");
    expect(translateError("error.unknown.key", ja)).toBe("error.unknown.key");
    expect(translateError(new Error("boom"), ja)).toBe("Error: boom");
  });

  it("translates nested detail keys", () => {
    expect(translateError("error.recording.mic_start: error.mic.busy", ja)).toBe(
      `${ja.errors["error.recording.mic_start"]} (${ja.errors["error.mic.busy"]})`,
    );
    // Translate nested error details recursively.
    expect(translateError("error.recording.mic_start: error.mic.input_config: cpal", en)).toBe(
      `${en.errors["error.recording.mic_start"]} (${en.errors["error.mic.input_config"]} (cpal))`,
    );
  });

  it("checks matching error keys across locales beyond the Record type", () => {
    expect(Object.keys(en.errors).sort()).toEqual(Object.keys(ja.errors).sort());
  });

  it("uses error.<domain>.<cause> for every error key", () => {
    for (const key of Object.keys(ja.errors)) {
      expect(key).toMatch(/^error\.[a-z_]+\.[a-z_]+$/);
    }
  });
});
