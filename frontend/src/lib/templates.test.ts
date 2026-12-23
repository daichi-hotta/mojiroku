import { describe, expect, it } from "vitest";
import { findSummary, templateLabel } from "./templates";
import type { Summary } from "./types";

describe("templateLabel", () => {
  // Match the Rust export tests.
  it("matches Rust export labels for known IDs in Japanese", () => {
    expect(templateLabel("minutes", "ja")).toBe("議事録");
    expect(templateLabel("summary", "ja")).toBe("要約");
    expect(templateLabel("action_items", "ja")).toBe("アクションアイテム");
  });

  it("matches Rust export labels for known IDs in English", () => {
    expect(templateLabel("minutes", "en")).toBe("Minutes");
    expect(templateLabel("summary", "en")).toBe("Summary");
    expect(templateLabel("action_items", "en")).toBe("Action Items");
  });

  it("falls back to localized Notes for unknown IDs", () => {
    expect(templateLabel("unknown", "ja")).toBe("メモ");
    expect(templateLabel("", "ja")).toBe("メモ");
    expect(templateLabel("unknown", "en")).toBe("Notes");
  });

  // Keep Rust fallback label tests in sync.
  it("uses current template names or Custom after deletion", () => {
    const custom = [{ id: "custom:a", name: "1on1" }];
    expect(templateLabel("custom:a", "ja", custom)).toBe("1on1");
    expect(templateLabel("custom:a", "en", custom)).toBe("1on1");
    expect(templateLabel("custom:gone", "ja", custom)).toBe("カスタム");
    expect(templateLabel("custom:gone", "en", custom)).toBe("Custom");
    expect(templateLabel("custom:a", "ja", null)).toBe("カスタム");
    expect(templateLabel("other:a", "ja", custom)).toBe("メモ");
    expect(templateLabel("other:a", "en", custom)).toBe("Notes");
    expect(templateLabel("minutes", "ja", custom)).toBe("議事録");
  });

  it("keeps the minutes export label separate from the UI label", () => {
    expect(templateLabel("minutes", "ja")).toBe("議事録");
  });
});

describe("findSummary", () => {
  const summaries: Summary[] = [
    { template_id: "summary", content: "s", action_items: [] },
    { template_id: "minutes", content: "m", action_items: [] },
  ];

  it("returns the summary for a matching template", () => {
    expect(findSummary(summaries, "minutes")?.content).toBe("m");
    expect(findSummary(summaries, "summary")?.content).toBe("s");
  });

  it("returns undefined if there is no match", () => {
    expect(findSummary(summaries, "action_items")).toBeUndefined();
    expect(findSummary([], "minutes")).toBeUndefined();
  });
});
