import { describe, expect, it } from "vitest";
import type { Dictation } from "@/lib/types";
import { byDay, markNewWords, withFirstPage, withOpen } from "./dictations";

const entry = (id: string, created_at = "2026-12-10T01:00:00Z"): Dictation => ({
  id,
  created_at,
  app: null,
  text: id,
  is_typed: true,
  has_audio: false,
});
const ids = (items: Dictation[]) => items.map((d) => d.id).join("");

describe("byDay", () => {
  it("puts today, yesterday and older days under their own headings", () => {
    const ago = (days: number) => {
      const noon = new Date();
      noon.setHours(12, 0, 0, 0);
      noon.setDate(noon.getDate() - days);
      return noon.toISOString();
    };
    const days = byDay([entry("a", ago(0)), entry("b", ago(0)), entry("c", ago(1)), entry("d", ago(5))], "en");
    expect(days.map((d) => ids(d.items))).toEqual(["ab", "c", "d"]);
    expect(days.slice(0, 2).map((d) => d.day)).toEqual(["Today", "Yesterday"]);
  });
});

describe("withFirstPage", () => {
  const loaded = ["c", "d", "e", "f"].map((id) => entry(id));
  it("keeps the older pages below a fresh first page", () => {
    expect(ids(withFirstPage(["a", "b", "c"].map((id) => entry(id)), loaded, 3))).toBe("abcdef");
  });
  it("drops them if entries in between are missing, or if everything fits on the first page", () => {
    expect(ids(withFirstPage(["x", "y", "z"].map((id) => entry(id)), loaded, 3))).toBe("xyz");
    expect(ids(withFirstPage(["a", "b"].map((id) => entry(id)), loaded, 3))).toBe("ab");
  });
});

describe("withOpen", () => {
  const at = (id: string, minute: number) => entry(id, `2026-12-10T01:0${minute}:00.000Z`);
  it("puts an entry with unfinished work in its place among those found", () => {
    const found = [at("a", 5), at("c", 1)];
    expect(ids(withOpen(found, [at("b", 3), at("c", 1)]))).toBe("abc");
    expect(withOpen(found, [at("a", 5)])).toBe(found);
    expect(ids(withOpen([], [at("b", 3)]))).toBe("b");
  });
});

describe("markNewWords", () => {
  const marked = (before: string, after: string) =>
    markNewWords(before, after)
      .map((p) => (p.isNew ? `[${p.text}]` : p.text))
      .join("");
  it("marks the words that the first text does not have", () => {
    expect(marked("Send the mail to Kim today", "Send the letter to Kim today")).toBe("Send the [letter] to Kim today");
    expect(marked("会議は三時から", "会議は四時から")).toContain("[");
  });
  it("marks nothing in the same text and all of a text after an empty one", () => {
    expect(marked("Good morning", "Good morning")).toBe("Good morning");
    expect(marked("", "Good morning")).toBe("[Good morning]");
  });
  it("does not mark a new comma", () => {
    expect(marked("Good morning Kim", "Good morning, Kim")).toBe("Good morning, Kim");
  });
  it("keeps every character of the second text", () => {
    const after = "それでは、明日の 10:30 に伺います。";
    expect(markNewWords("では明日十時半に伺います", after).map((p) => p.text).join("")).toBe(after);
  });
});
