import { describe, expect, it } from "vitest";
import { meetingDocxBody } from "./docx";

function body(content: string | null, text = "おはよう"): string {
  const summaries = content === null ? [] : [{ template_id: "minutes", content, action_items: [] }];
  return meetingDocxBody(
    {
      recording: { id: "r1", source_type: "file", title: "A & B", duration_ms: 65_000, sample_rate: 16_000, created_at: "2026-06-27T01:02:03Z" },
      transcript: { language: "ja", segments: [{ idx: 0, start_ms: 0, end_ms: 1_000, text, speaker_id: "S1" }] },
      summaries,
      speakers: [{ id: "S1", label: "話者1", display_name: "田中" }],
    },
    "ja",
  );
}

/** One line for each paragraph: style, list level and number, text. */
const outline = (xml: string) =>
  [...xml.matchAll(/<w:p>(.*?)<\/w:p>/g)].map(([, p]) => {
    const val = (tag: string) => new RegExp(`<w:${tag} w:val="(.*?)"`).exec(p)?.[1];
    const list = val("numId") ? `${val("ilvl")}/${val("numId")} ` : "";
    return `${val("pStyle") ?? "-"}: ${list}${p.replace(/<.*?>/g, "")}`;
  });
const HEAD = ["Title: A &amp; B", "-: 2026-06-27 · 1分 · 田中"];
const TRANSCRIPT = ["Heading1: 文字起こし", "-: 田中: おはよう"];
const text = (s: string, format = "") => `<w:r>${format && `<w:rPr>${format}</w:rPr>`}<w:t xml:space="preserve">${s}</w:t></w:r>`;

describe("meetingDocxBody (#635)", () => {
  it("writes a recording without summaries", () => {
    expect(outline(body(null))).toEqual([...HEAD, ...TRANSCRIPT]);
    expect(body(null)).toContain(text("田中", "<w:b/>") + text(": ") + text("おはよう"));
  });

  it("writes headings, nested lists, tasks and numbered lists of their own", () => {
    const md = "# 議事録\n## 議題\n- a\n  - b\n### 決定\n1. c\n2. d\n---\n文\n1. e\n- [ ] f\n- [x] g";
    const list = ["0/2 c", "0/2 d"].map((s) => `ListParagraph: ${s}`);
    const rest = ["0/3 e", "☐ f", "☑ g"].map((s) => `ListParagraph: ${s}`);
    const start = ["Heading1: 議事録", "Heading2: 議題", "ListParagraph: 0/1 a", "ListParagraph: 1/1 b", "Heading3: 決定"];
    expect(outline(body(md))).toEqual([...HEAD, ...start, ...list, "-: 文", ...rest, ...TRANSCRIPT]);
  });

  it("goes on with a numbered list after bullets, text or a deeper list", () => {
    const numbers = (md: string) => outline(body(md)).flatMap((l) => /^ListParagraph: (.*)/.exec(l)?.[1] ?? []);
    expect(numbers("1. a\n   - b\n2. c\n\n文\n\n3. d\n   - e\n1. f")).toEqual(["0/2 a", "1/1 b", "0/2 c", "0/2 d", "1/1 e", "0/3 f"]);
    // Numbers that Word would count in another way are text.
    expect(numbers("1. a\n2. b\n\n文\n\n5. c\n6. d\n\n文\n\n7. e")).toEqual(["0/2 a", "0/2 b", "5. c", "6. d", "7. e"]);
    expect(numbers("1. a\n  - b\n    1. c\n    2. d\n2. e\n  1. f")).toEqual(["0/2 a", "1/1 b", "2/3 c", "2/3 d", "0/2 e", "1/2 f"]);
  });

  it("fills up a short row and makes the first row bold", () => {
    const cell = (s: string) => `<w:tc><w:p>${s}</w:p></w:tc>`;
    const first = cell(text("担当", "<w:b/>")) + cell(text("期限", "<w:b/>"));
    expect(body("| 担当 | 期限 |\n|---|---|\n| 佐藤 |")).toContain(
      `<w:tr>${first}</w:tr><w:tr>${cell(text("佐藤"))}${cell("")}</w:tr></w:tbl>`,
    );
  });

  it("formats a line, keeps its breaks, and leaves out what XML does not allow", () => {
    const xml = body("x **b***i*`c`[l](https://example.com)\ny", "a & <b>\u0001\uD800\uFFFF 😀");
    expect(xml).toContain(text("x ") + text("b", "<w:b/>") + text("i", "<w:i/>") + text("c") + text("l (https://example.com)"));
    expect(xml).toContain('<w:br/><w:t xml:space="preserve">y</w:t>');
    expect(xml).toContain(text("a &amp; &lt;b&gt; 😀"));
  });
});
