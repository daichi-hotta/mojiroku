// Export PDF via the system print dialog.
//
// Hide #root and portals in print media. Show only #mojiroku-print-root under body and call
// top-level window.print().
//
// Hidden iframe printing fails on macOS WKWebView. Wry's native print operation renders the main
// frame (tauri#3066, wry#713).
//
// System fonts like Hiragino keep Japanese text searchable and selectable. Tell users to choose Save
// as PDF in the macOS print dialog.
import { dicts } from "@/i18n";
import { exportBaseName, localDay } from "./share";
import {
  speakerName,
  speakingSpeakerNames,
  type CustomTemplate,
  type Lang,
  type RecordingDetail,
} from "./types";
import { templateLabel } from "./templates";

const PRINT_ROOT_ID = "mojiroku-print-root";
const PRINT_STYLE_ID = "mojiroku-print-style";

/** Escape HTML and XML special characters. */
export function esc(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/** Apply bold markers after escaping. */
function inlineHtml(s: string): string {
  return esc(s)
    .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
    .replace(/__(.+?)__/g, "<strong>$1</strong>");
}

/** Horizontal rules */
function isThematicBreak(t: string): boolean {
  return /^(-{3,}|\*{3,}|_{3,})$/.test(t);
}

/** Split table rows into cells. */
function splitTableRow(line: string): string[] {
  let t = line.trim();
  if (t.startsWith("|")) t = t.slice(1);
  if (t.endsWith("|")) t = t.slice(0, -1);
  return t.split("|").map((c) => c.trim());
}

/** Detect table separators. */
function isTableSeparator(line: string): boolean {
  const t = line.trim();
  if (!t.includes("|") || !t.includes("-")) return false;
  return splitTableRow(t).every((c) => /^:?-+:?$/.test(c));
}

/** Build HTML tables from headers and body rows. */
function renderTable(header: string[], rows: string[][]): string {
  const th = header.map((c) => `<th>${inlineHtml(c)}</th>`).join("");
  const body = rows
    .map((r) => `<tr>${r.map((c) => `<td>${inlineHtml(c)}</td>`).join("")}</tr>`)
    .join("");
  return `<table><thead><tr>${th}</tr></thead><tbody>${body}</tbody></table>`;
}

/**
 * Convert a subset of summary Markdown into HTML.
 */
function mdToHtml(md: string): string {
  const out: string[] = [];
  const lines = md.split(/\r?\n/);
  let inList = false;
  const closeList = () => {
    if (inList) {
      out.push("</ul>");
      inList = false;
    }
  };
  for (let i = 0; i < lines.length; i++) {
    const t = lines[i].trim();
    if (t === "" || isThematicBreak(t)) {
      closeList();
      continue;
    }
    // Recognize a table by pipes followed by a separator.
    if (t.includes("|") && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      closeList();
      const header = splitTableRow(t);
      const rows: string[][] = [];
      i += 2; // Consume header and separator.
      while (i < lines.length && lines[i].trim() !== "" && lines[i].includes("|")) {
        rows.push(splitTableRow(lines[i]));
        i++;
      }
      i--; // Offset the loop increment.
      out.push(renderTable(header, rows));
      continue;
    }
    const h = /^(#{1,6})\s+(.*)$/.exec(t);
    if (h) {
      closeList();
      const text = h[2].replace(/^#+\s*/, ""); // Strip doubled heading markers.
      const level = Math.min(h[1].length + 1, 4); // Reserve h1 for the meeting title.
      out.push(`<h${level}>${inlineHtml(text)}</h${level}>`);
      continue;
    }
    const b = /^[-*+]\s+(.*)$/.exec(t);
    if (b) {
      if (!inList) {
        out.push("<ul>");
        inList = true;
      }
      out.push(`<li>${inlineHtml(b[1])}</li>`);
      continue;
    }
    closeList();
    out.push(`<p>${inlineHtml(t)}</p>`);
  }
  closeList();
  return out.join("\n");
}

/**
 * Strip a duplicate leading section heading.
 */
export function stripRedundantTitle(md: string, label: string): string {
  const lines = md.split(/\r?\n/);
  let i = 0;
  while (i < lines.length && lines[i].trim() === "") i++;
  if (i < lines.length) {
    const h = /^#{1,6}\s+(.*)$/.exec(lines[i].trim());
    if (h && h[1].replace(/^#+\s*/, "").trim() === label) {
      return lines.slice(i + 1).join("\n");
    }
  }
  return md;
}

/** Page margins apply globally. */
const PAGE_CSS = `@page { margin: 18mm 16mm; }`;

/**
 * Light print styles and page breaks.
 */
function contentCss(root: string): string {
  return `
${root} { font-family: -apple-system, "Hiragino Sans", "Hiragino Kaku Gothic ProN", "Yu Gothic", "Noto Sans JP", sans-serif; color: #1a1a1a; line-height: 1.7; font-size: 11pt; }
${root} h1 { font-size: 18pt; margin: 0 0 4pt; line-height: 1.4; }
${root} .meta { color: #666; font-size: 9.5pt; margin: 0 0 14pt; }
${root} h2 { font-size: 13pt; margin: 16pt 0 6pt; padding-bottom: 3pt; border-bottom: 1px solid #ddd; break-after: avoid; }
${root} h3, ${root} h4 { font-size: 11.5pt; margin: 10pt 0 4pt; break-after: avoid; }
${root} p { margin: 0 0 6pt; orphans: 2; widows: 2; }
${root} ul { margin: 0 0 8pt; padding-left: 20pt; list-style: disc; }
${root} li { margin: 0 0 3pt; }
${root} table { border-collapse: collapse; width: 100%; margin: 6pt 0 10pt; font-size: 10pt; }
${root} th, ${root} td { border: 1px solid #ccc; padding: 3pt 6pt; text-align: left; vertical-align: top; }
${root} th { background: #f3f4f6; font-weight: 600; }
${root} tr { break-inside: avoid; }
${root} .turn { break-inside: avoid; margin: 0 0 4pt; }
${root} .transcript { margin-top: 6pt; }
`;
}

/** Title, and the line with date, length and speakers. Plain text. */
export function meetingHead(detail: RecordingDetail, lang: Lang): { title: string; meta: string } {
  const { format: f, output: o } = dicts[lang];
  const r = detail.recording;
  const date = localDay(r.created_at);
  const durMin = Math.round(r.duration_ms / 60000);
  const speakers = speakingSpeakerNames(detail).join(f.listSeparator);
  return {
    title: r.title?.trim() || o.fallbackTitle,
    meta: [date, f.durationMin(durMin), speakers].filter(Boolean).join(" · "),
  };
}

/**
 * Meeting title, metadata, summaries and transcript.
 */
export function meetingPrintBody(
  detail: RecordingDetail,
  lang: Lang,
  custom?: CustomTemplate[] | null,
): string {
  const { title, meta } = meetingHead(detail, lang);

  const summaries = detail.summaries
    .map((s) => {
      const label = templateLabel(s.template_id, lang, custom);
      return `<section class="sum"><h2>${esc(label)}</h2>${mdToHtml(
        stripRedundantTitle(s.content, label),
      )}</section>`;
    })
    .join("\n");

  const turns = detail.transcript.segments
    .map((seg) => {
      const who = seg.speaker_id
        ? `<strong>${esc(speakerName(seg.speaker_id, detail.speakers, lang))}</strong>: `
        : "";
      return `<p class="turn">${who}${esc(seg.text)}</p>`;
    })
    .join("\n");

  return `<h1>${esc(title)}</h1>
<p class="meta">${esc(meta)}</p>
${summaries}
<section class="transcript"><h2>${dicts[lang].output.transcriptHeading}</h2>
${turns}
</section>`;
}

/**
 * Build a standalone print document.
 */
export function meetingPrintHtml(detail: RecordingDetail, lang: Lang): string {
  const title = esc(detail.recording.title?.trim() || dicts[lang].output.fallbackTitle);
  return `<!doctype html><html lang="${lang}"><head><meta charset="utf-8"><title>${title}</title><style>${PAGE_CSS}
html, body { margin: 0; padding: 0; }
${contentCss("body")}</style></head><body>
${meetingPrintBody(detail, lang)}
</body></html>`;
}

/** Hide print content on screen. */
const PRINT_CSS = `
@media screen { #${PRINT_ROOT_ID} { display: none !important; } }
@media print {
  ${PAGE_CSS}
  /* Override app overflow constraints when printing.
     A fixed height can clip print-root to one page. */
  html, body { background: #fff !important; margin: 0; padding: 0; height: auto !important; min-height: 0 !important; overflow: visible !important; }
  body > *:not(#${PRINT_ROOT_ID}) { display: none !important; }
  #${PRINT_ROOT_ID} { display: block !important; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
  ${contentCss(`#${PRINT_ROOT_ID}`)}
}
`;

let printing = false;

/**
 * Attach print content directly under body.
 */
export function printMeetingPdf(detail: RecordingDetail, lang: Lang, custom?: CustomTemplate[] | null): void {
  if (printing) return; // Ignore repeat print requests.
  printing = true;
  const prevTitle = document.title;

  try {
    // Remove leftover nodes if afterprint never fired.
    document.getElementById(PRINT_ROOT_ID)?.remove();
    document.getElementById(PRINT_STYLE_ID)?.remove();

    // Set the default PDF filename via document.title.
    document.title = exportBaseName(detail);

    const style = document.createElement("style");
    style.id = PRINT_STYLE_ID;
    style.textContent = PRINT_CSS;

    const root = document.createElement("div");
    root.id = PRINT_ROOT_ID;
    root.innerHTML = meetingPrintBody(detail, lang, custom);

    document.head.appendChild(style);
    document.body.appendChild(root);

    let done = false;
    const cleanup = () => {
      if (done) return;
      done = true;
      window.removeEventListener("afterprint", cleanup);
      style.remove();
      root.remove();
      document.title = prevTitle;
      printing = false;
    };
    window.addEventListener("afterprint", cleanup);

    // Print after layout and schedule fallback cleanup if afterprint never fires.
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        try {
          window.print();
        } finally {
          setTimeout(cleanup, 60000);
        }
      }),
    );
  } catch (e) {
    // Restore the DOM, title and flag after synchronous failures so users can retry.
    document.getElementById(PRINT_ROOT_ID)?.remove();
    document.getElementById(PRINT_STYLE_ID)?.remove();
    document.title = prevTitle;
    printing = false;
    throw e;
  }
}
