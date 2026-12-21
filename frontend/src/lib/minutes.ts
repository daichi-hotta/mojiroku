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
}

/** Split the minutes around the list under the やること heading, or null when there is none. */
export function splitTodoSection(content: string): TodoSplit | null {
  const lines = content.split("\n");
  const start = lines.findIndex((l) => {
    const h = headingOf(l);
    return h !== null && TODO_HEADINGS.has(h);
  });
  if (start < 0) return null;
  let end = lines.findIndex((l, i) => i > start && headingOf(l) !== null);
  if (end < 0) end = lines.length;
  return {
    before: lines.slice(0, start + 1).join("\n"),
    after: lines.slice(end).join("\n"),
  };
}
