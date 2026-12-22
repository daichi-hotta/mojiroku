// The minutes since Issue #222: 決まったこと / やること / 話の流れ. Rust saves the to-dos also as
// `action_items`, which the detail view shows as checkbox rows in place of the やること list.
// Minutes saved before that have other headings and no action items and render as before.

const TODO_HEADINGS = new Set(["やること", "to-dos", "to-do", "todos", "todo", "to do"]);

/** The heading text of a Markdown line (`# やること`, `## To-dos:`, `**やること**`), lower-cased. */
function headingOf(line: string): string | null {
  const t = line.trim();
  let text: string;
  if (t.startsWith("#")) text = t.replace(/^#+/, "");
  else if (t.startsWith("**") && t.endsWith("**") && t.length > 4) text = t.slice(2, -2);
  else return null;
  return text.replace(/\*/g, "").trim().replace(/[:：]$/, "").trim().toLowerCase();
}

export interface TodoSplit {
  /** Everything up to and including the やること heading line. */
  before: string;
  /** Everything from the next heading on (empty when the to-dos are last). */
  after: string;
  /**
   * True when every line under the heading is a list item that Rust turns into an action item
   * (`- `, `* `, `・`, `1. `). Otherwise the rows would hide text (a continuation line, a `+`
   * bullet, a note), so the section stays Markdown. Also false when a later heading is a to-do
   * heading too: Rust collects the items under every one, so the rows would repeat them.
   */
  plain: boolean;
}

/** Same markers as `list_item` in crates/mojiroku-core/src/summarize/minutes.rs. */
function isListItem(line: string): boolean {
  const t = line.trim();
  return t.startsWith("- ") || t.startsWith("* ") || t.startsWith("・") || /^\d+\. /.test(t);
}

/** Split the minutes around the list under the やること heading, or null when there is none. */
export function splitTodoSection(content: string): TodoSplit | null {
  const lines = content.split("\n");
  const isTodoHeading = (l: string) => {
    const h = headingOf(l);
    return h !== null && TODO_HEADINGS.has(h);
  };
  const start = lines.findIndex(isTodoHeading);
  if (start < 0) return null;
  let end = lines.findIndex((l, i) => i > start && headingOf(l) !== null);
  if (end < 0) end = lines.length;
  return {
    before: lines.slice(0, start + 1).join("\n"),
    after: lines.slice(end).join("\n"),
    plain:
      lines.slice(start + 1, end).every((l) => l.trim() === "" || isListItem(l)) &&
      !lines.slice(end).some(isTodoHeading),
  };
}
