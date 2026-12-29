// The body of a Word file. `crates/mojiroku-core/src/export/docx.rs` has the styles and numbering.
import { dicts } from "@/i18n";
import { INLINE, numberItems, parseMarkdown } from "./markdown";
import { esc, meetingHead, stripRedundantTitle } from "./print";
import { templateLabel } from "./templates";
import { speakerName, type CustomTemplate, type Lang, type RecordingDetail } from "./types";

/** Characters that XML 1.0 does not allow. With the flag `u` this includes a lone surrogate. */
const NOT_XML = /[^\t\n\r\u{20}-\u{D7FF}\u{E000}-\u{FFFD}\u{10000}-\u{10FFFF}]/gu;
const BOLD = "<w:b/>";

function run(text: string, format = ""): string {
  const lines = esc(text.replace(NOT_XML, "")).split(/\r\n?|\n/);
  const content = lines.map((line) => `<w:t xml:space="preserve">${line}</w:t>`).join("<w:br/>");
  return `<w:r>${format && `<w:rPr>${format}</w:rPr>`}${content}</w:r>`;
}

/** Runs of a line, split like `renderInline`. `split` puts the marked parts at the odd places. */
function inline(text: string, format = ""): string {
  const runs = text.split(INLINE).map((part, i) => {
    if (i % 2 === 0) return part && run(part, format);
    if (/^(\*\*|__)/.test(part)) return run(part.slice(2, -2), BOLD);
    if (part.startsWith("[")) {
      const [label, address] = part.slice(1, -1).split("](");
      return run(address.replace(/^mailto:/, "") === label ? label : `${label} (${address})`, format);
    }
    return run(part.slice(1, -1), part.startsWith("*") ? `${format}<w:i/>` : format);
  });
  return runs.join("");
}

function para(content: string, style?: string, more = ""): string {
  return `<w:p>${style ? `<w:pPr><w:pStyle w:val="${style}"/>${more}</w:pPr>` : ""}${content}</w:p>`;
}

/** Word needs the same number of cells in every row, and a paragraph in every cell. */
function table(rows: string[][]): string {
  const columns = Math.max(0, ...rows.map((r) => r.length));
  if (!columns) return "";
  // 9072 twentieths of a point lie between the margins.
  const grid = `<w:gridCol w:w="${Math.floor(9072 / columns)}"/>`.repeat(columns);
  const body = rows.map((row, i) => {
    const cells = Array.from({ length: columns }, (_, c) => para(inline(row[c] ?? "", i ? "" : BOLD)));
    return `<w:tr>${cells.map((cell) => `<w:tc>${cell}</w:tc>`).join("")}</w:tr>`;
  });
  // Word joins two tables that have no paragraph between them.
  return `<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="5000" w:type="pct"/></w:tblPr><w:tblGrid>${grid}</w:tblGrid>${body.join("")}</w:tbl><w:p/>`;
}

/** The inner XML of `<w:body>`, with the content of `meetingPrintBody`. */
export function meetingDocxBody(detail: RecordingDetail, lang: Lang, custom?: CustomTemplate[] | null): string {
  // Number 1 is the bullets. Every numbered list takes the next one, so it starts at 1.
  let lastNumber = 1;
  // `open` has the last list at each depth: its next number in Word, and whether Word counted the last item.
  // Word counts only paragraphs with a number of its own, and starts a deeper level again after one above it.
  const markdown = (md: string, open: { id: number; next: number; counted: boolean }[] = []) =>
    parseMarkdown(md).flatMap((b) => {
      if (b.kind === "rule") return [];
      if (b.kind === "table") return table(b.rows);
      if (b.kind === "para") return para(inline(b.text));
      if (b.kind === "heading") return para(inline(b.text), b.level <= 2 ? "Heading2" : "Heading3");
      return numberItems(b.items).map(({ it: { depth, text, checked }, n }) => {
        // Bullets have the id 1. The id 0 is a number that Word would count in another way: it is written as text.
        let id = b.ordered ? 0 : 1;
        if (b.ordered) {
          open.length = Math.min(open.length, depth + 1);
          const here = open[depth];
          if (checked !== null || (n !== 1 && here?.next !== n)) open.forEach((o) => (o.counted = false));
          else {
            const above = here ? undefined : open.filter(Boolean).pop();
            id = here?.next === n ? here.id : above?.counted ? above.id : ++lastNumber;
            open[depth] = { id, next: n + 1, counted: true };
          }
        }
        const mark = checked === null ? !id && `${n}. ` : checked ? "☑ " : "☐ ";
        const list = `<w:numPr><w:ilvl w:val="${depth}"/><w:numId w:val="${id}"/></w:numPr>`;
        if (!mark) return para(inline(text), "ListParagraph", list);
        const indent = `<w:ind w:left="${420 * (depth + 1)}" w:hanging="420"/>`;
        return para(run(mark) + inline(text), "ListParagraph", indent);
      });
    });

  const { title, meta } = meetingHead(detail, lang);
  const summaries = detail.summaries.flatMap((s) => {
    const label = templateLabel(s.template_id, lang, custom);
    return [para(run(label), "Heading1"), ...markdown(stripRedundantTitle(s.content, label))];
  });
  const turns = detail.transcript.segments.map(({ speaker_id: id, text }) =>
    para((id ? run(speakerName(id, detail.speakers, lang), BOLD) + run(": ") : "") + run(text)),
  );
  const heading = para(run(dicts[lang].output.transcriptHeading), "Heading1");
  return [para(run(title), "Title"), para(run(meta)), ...summaries, heading, ...turns].join("");
}
