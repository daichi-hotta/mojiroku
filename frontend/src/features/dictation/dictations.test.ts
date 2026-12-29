import { describe, expect, it } from "vitest";
import type { Dictation } from "@/lib/types";
import { replaceEdits } from "@/lib/find";
import { byDay, markNewWords, newTerms, replacedTerms, withFirstPage, withOpen } from "./dictations";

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

describe("replacedTerms", () => {
  /** As the search does it: in any letter case, without the spaces around the words. */
  const replaceAll = (lines: string[], words: string, typed: string) =>
    replacedTerms(replaceEdits(lines.map((text, idx) => ({ idx, text, start_ms: 0, end_ms: 0, speaker_id: null })), words, typed), words, typed, []);
  const replace = (lines: string[], words: string, typed: string, known: string[] = []) =>
    replacedTerms(lines.map((before) => ({ before, after: before.split(words).join(typed) })), words, typed, known);
  it("offers the typed name wherever the lines have it", () => {
    expect(replace(["Torry said so.", "I like Torry."], "Torry", "Tauri")).toEqual(["Tauri"]);
    expect(replace(["Github is down."], "Github", "GitHub")).toEqual(["GitHub"]);
    expect(replace(["kubernates 設定完了"], "kubernates", "kubernetes")).toEqual(["kubernetes"]);
    expect(replace(["kubernates 設定 kubernates 完了"], "kubernates", "kubernetes")).toEqual(["kubernetes"]);
    expect(replace(["Ask Dr. Kin"], "Kin", "Kim")).toEqual(["Kim"]);
    expect(replace(["Torry、明日から使います"], "Torry", "Tauri")).toEqual(["Tauri"]);
    expect(replaceAll(["Torryを使う"], "torry ", "tauri")).toEqual(["tauri"]);
    expect(replace(["Use the Torry-based build."], "Torry", "Tauri")).toEqual(["Tauri"]);
    expect(replace(["what kin of"], "kin", "Kim")).toEqual(["Kim"]);
    expect(replace(["We use github actions here."], "github actions", "GitHub Actions")).toEqual(["GitHub Actions"]);
    expect(replace(["校庭表を直します"], "校庭表", "工程表")).toEqual(["工程表"]);
    expect(replace(["ノードを入れる"], "ノード", "Node.js")).toEqual(["Node.js"]);
  });
  it("offers no everyday word, no known term and no single letter", () => {
    expect(replace(["We chip it."], "chip", "ship")).toEqual([]);
    expect(replace(["We chip it.", "chip it. これで決まりです"], "chip", "ship")).toEqual([]);
    expect(replaceAll(["Than we ship on Friday."], " Than", "Then")).toEqual([]);
    expect(replace(["We mat 田中 yesterday"], "mat", "met")).toEqual([]);
    expect(replace(["We mat 田中さん yesterday"], "mat", "met")).toEqual([]);
    expect(replace(["Torry said so.", "Torry?"], "Torry", "Tauri")).toEqual([]);
    expect(replace(["Use the Torry-based build."], "Torry", "Tauri", ["Tauri"])).toEqual([]);
    expect(replace(["校程表を直します"], "校", "工")).toEqual(["工程表"]);
  });
});

describe("newTerms", () => {
  const terms = (before: string, after: string, known: string[] = []) => newTerms(before, after, known);
  it("finds the word that was misheard", () => {
    expect(terms("校庭表を直します", "工程表を直します")).toEqual(["工程表"]);
    expect(terms("明日の再送を頼みます", "明日の採草を頼みます")).toEqual(["採草"]);
    expect(terms("精製AIを使う", "生成AIを使う")).toEqual(["生成AI"]);
    expect(terms("クロードコードで書く", "Claude Code で書く")).toEqual(["Claude Code"]);
    expect(terms("ノードを入れる", "Node.jsを入れる")).toEqual(["Node.js"]);
  });
  it("finds only names in an English text", () => {
    expect(terms("Send the mail to Kim today", "Send the letter to Kim today")).toEqual([]);
    expect(terms("Ask torry about it", "Ask Tauri about it")).toEqual(["Tauri"]);
    expect(terms("A plan is ready", "The plan is ready")).toEqual([]);
  });
  it("takes a name as a whole, also at the start of a sentence", () => {
    expect(terms("Cloud cord is great", "Claude Code is great")).toEqual(["Claude Code"]);
    expect(terms("Ask Dr. Kin", "Ask Dr. Kim")).toEqual(["Kim"]);
    expect(terms("This is Kin's desk", "This is Kim's desk")).toEqual(["Kim"]);
    expect(terms("Thanks for that\nA plan is ready", "Thanks for that\nTheir plan is ready")).toEqual([]);
    expect(terms('Read "a plan" today', 'Read "Some plan" today')).toEqual([]);
  });
  it("does not take a contraction for a name", () => {
    expect(terms("Yes, am coming today", "Yes, I'm coming today")).toEqual([]);
    expect(terms("Yes, will be there", "Yes, I’ll be there")).toEqual([]);
  });
  it("finds only names in an English text with a Japanese name in it", () => {
    expect(terms("Send the mail to 田中", "Send the letter to 田中")).toEqual([]);
    expect(terms("Send the mail to 棚か", "Send the mail to 田中")).toEqual(["田中"]);
  });
  it("offers whole words without the words around them", () => {
    expect(terms("明日棚かさんと会う", "明日田中さんと会う")).toEqual(["田中"]);
    expect(terms("三つ森を送ってください", "見積もりを送ってください")).toEqual([]);
    expect(terms("計画を皆押す", "計画を見直す")).toEqual([]);
    expect(terms("お客さんに送る", "お客様に送る")).toEqual([]);
    expect(terms("田名部様に送る", "渡辺様に送る")).toEqual(["渡辺"]);
  });
  it("leaves out numbers with what is around them", () => {
    expect(terms("会議は三時から", "会議は四時から")).toEqual([]);
    expect(terms("2件あります", "3件あります")).toEqual([]);
    expect(terms("会議は午後2時から", "会議は午後3時から")).toEqual([]);
    expect(terms("会議は10時から", "会議は10時半から")).toEqual([]);
    expect(terms("これは第2回です", "これは第3回です")).toEqual([]);
    expect(terms("It took 2 hours", "It took 3.5 hours")).toEqual([]);
    expect(terms("See you at 4pm", "See you at 5pm")).toEqual([]);
    expect(terms("Please send him two copies", "Please send Kim 5 copies")).toEqual(["Kim"]);
    expect(terms("葉へ行くのは明日です", "千葉へ行くのは明日です")).toEqual(["千葉"]);
    expect(terms("ジーピーティーを使う", "GPT-4を使う")).toEqual(["GPT-4"]);
  });
  it("leaves out hiragana, single letters and known terms", () => {
    expect(terms("これを送る", "それを送る")).toEqual([]);
    expect(terms("木を見る", "気を見る")).toEqual([]);
    expect(terms("校庭表を直します", "工程表を直します", ["工程表"])).toEqual([]);
  });
  it("offers nothing for a text that was rewritten or only shortened", () => {
    expect(terms("はい", "青森と秋田と岩手と宮城へ行く")).toEqual([]);
    expect(terms("はい", "明日の会議は中止です")).toEqual([]);
    expect(terms("Good morning", "The call is on Monday")).toEqual([]);
    expect(terms("工程表を直して送ります", "工程表を送ります")).toEqual([]);
  });
});
