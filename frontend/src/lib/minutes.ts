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

const FLOW_HEADINGS = new Set(["話の流れ", "flow"]);

export interface FlowTopic {
  /** The start time in milliseconds. */
  ms: number;
  /** The time as written (`00:14`, `75:04`, `1:02:03`, or a whole range such as `00:11〜00:40`). */
  time: string;
  /** The rest of the topic line. */
  text: string;
  /** The lines after the topic line up to the next topic, as Markdown (empty when none). */
  more: string;
}

export interface FlowSplit {
  /** Everything up to and including the 話の流れ heading line. */
  before: string;
  topics: FlowTopic[];
  /** Everything from the next heading on (empty when the flow is last). */
  after: string;
}

// `- 00:14 text`, `- **75:04** text`, `- 1:02:03 text`, `- 00:11〜00:40 text` (the start decides
// `ms`; the whole range is kept in `time`).
const TIME = String.raw`(?:\d+:)?\d+:[0-5]\d`;
const TOPIC = new RegExp(
  String.raw`^\s*(?:[-*]\s+|・\s*|\d+\.\s+)(\*\*)?((${TIME})(?:\s*[〜～~–-]\s*${TIME})?)\1\s*[:：]?\s*(.*)$`,
);

function topicOf(line: string): Omit<FlowTopic, "more"> | null {
  const m = TOPIC.exec(line);
  if (!m) return null;
  const ms = m[3].split(":").reduce((acc, p) => acc * 60 + Number(p), 0) * 1000;
  return { ms, time: m[2], text: m[4] };
}

/**
 * Split the minutes around the topic list under the 話の流れ (Flow) heading, or null when there is
 * none or its first line is no topic with a time (「なし」). Other lines stay with the topic above.
 */
export function splitFlowSection(content: string): FlowSplit | null {
  const lines = content.replace(/\r\n?/g, "\n").split("\n");
  const start = lines.findIndex((l) => {
    const h = headingOf(l);
    return h !== null && FLOW_HEADINGS.has(h);
  });
  if (start < 0) return null;
  let end = lines.findIndex((l, i) => i > start && headingOf(l) !== null);
  if (end < 0) end = lines.length;
  const body = lines.slice(start + 1, end);
  const first = body.findIndex((l) => l.trim() !== "");
  if (first < 0 || !topicOf(body[first])) return null;
  const topics: FlowTopic[] = [];
  for (const line of body.slice(first)) {
    const topic = topicOf(line);
    if (topic) topics.push({ ...topic, more: "" });
    else topics[topics.length - 1].more += `${line}\n`;
  }
  for (const t of topics) t.more = t.more.replace(/^(?:[ \t]*\n)+/, "").trimEnd();
  return { before: lines.slice(0, start + 1).join("\n"), topics, after: lines.slice(end).join("\n") };
}

export interface TopicPiece {
  /** The index of the topic, or null for the time before the first topic. */
  topic: number | null;
  /** The share of the recording, from 0 to 1. */
  share: number;
}

/**
 * The pieces of the bar above the topics (Issue #397): one per topic up to the next one, the last
 * up to the end of the recording. Null with fewer than two topics, with times that do not rise, with
 * a time past the end, or without a duration.
 */
export function topicPieces(topics: readonly FlowTopic[], durationMs: number | null): TopicPiece[] | null {
  if (!durationMs || durationMs <= 0 || topics.length < 2) return null;
  if (topics.some((t, i) => i > 0 && t.ms <= topics[i - 1].ms)) return null;
  if (topics[topics.length - 1].ms >= durationMs) return null;
  const pieces: TopicPiece[] = topics[0].ms > 0 ? [{ topic: null, share: topics[0].ms / durationMs }] : [];
  topics.forEach((t, i) => {
    const end = i + 1 < topics.length ? topics[i + 1].ms : durationMs;
    pieces.push({ topic: i, share: (end - t.ms) / durationMs });
  });
  return pieces;
}

/**
 * The index of the topic playing at `ms` (the one with the latest start not after it, even when the
 * times are out of order), or -1 before the first.
 */
export function topicAt(topics: readonly FlowTopic[], ms: number): number {
  let at = -1;
  topics.forEach((t, i) => {
    if (t.ms <= ms && (at < 0 || t.ms >= topics[at].ms)) at = i;
  });
  return at;
}
