import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { TranscriptList } from "@/components/composite";
import { I18nCtx, dicts } from "@/i18n";
import type { Segment } from "@/lib/types";

const seg = (idx: number, speaker_id: string | null): Segment => ({
  idx,
  start_ms: idx * 1000,
  end_ms: idx * 1000 + 900,
  text: `line ${idx}`,
  speaker_id,
});
const speakers = [
  { id: "self", label: "You", display_name: null },
  { id: "S1", label: "Guest 1", display_name: "Alex" },
];
const rows = (segments: Segment[], sides: boolean) =>
  renderToStaticMarkup(
    <I18nCtx.Provider value={{ lang: "en", t: dicts.en, setLang: vi.fn() }}>
      <TranscriptList segments={segments} speakers={speakers} sides={sides} />
    </I18nCtx.Provider>,
  )
    .split("<li")
    .slice(1);

describe("TranscriptList of a meeting (#472)", () => {
  it("puts the user's own lines right and everyone else left, also an unknown speaker", () => {
    const right = rows([seg(0, "S1"), seg(1, "self"), seg(2, null)], true).map((li) => li.includes("items-end"));
    expect(right).toEqual([false, true, false]);
  });
  it("names a speaker once for lines in a row", () => {
    const named = rows([seg(0, "S1"), seg(1, "S1"), seg(2, "self"), seg(3, "S1")], true).map(
      (li) => !li.includes("sr-only"),
    );
    expect(named).toEqual([true, false, true, true]);
  });
  it("marks every line of an unknown speaker, also while nothing can be corrected", () => {
    const [, ...unknown] = rows([seg(0, "S1"), seg(1, null), seg(2, null)], true);
    for (const li of unknown) {
      expect(li).toContain(dicts.en.composite.speakerUnknown);
      expect(li).not.toContain("sr-only");
      expect(li).not.toContain("<button");
    }
  });
  it("keeps plain rows when no speaker is known, as nobody can tell the sides", () => {
    const plain = rows([seg(0, null), seg(1, null)], true);
    expect(plain.every((li) => !li.includes("rounded-card") && !li.includes("sr-only"))).toBe(true);
  });
  it("keeps plain rows with a speaker each without sides", () => {
    const plain = rows([seg(0, "self"), seg(1, "self")], false);
    expect(plain.every((li) => li.includes("You") && !li.includes("rounded-card"))).toBe(true);
  });
});
