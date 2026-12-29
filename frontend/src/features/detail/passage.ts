import type { Segment } from "@/lib/types";

export interface Passage {
  /** The lines that go, in order. */
  lines: Segment[];
  /** What becomes silent. It ends where the lines around it begin and end. */
  startMs: number;
  /** Null: to the end of the audio, which the saved length does not always tell. */
  endMs: number | null;
}

/** A line without a length counts as a moment, as in `remove_passage`. */
const endOf = (seg: Segment) => Math.max(seg.end_ms, seg.start_ms + 1);

/**
 * The passage between two lines, whichever comes first. Two people can talk at once, and their sound is one: a line
 * that overlaps the passage goes too.
 */
export function passageBetween(segments: Segment[], a: number, b: number): Passage | null {
  const chosen = segments.filter((seg) => seg.idx >= Math.min(a, b) && seg.idx <= Math.max(a, b));
  if (chosen.length === 0) return null;
  let lines = chosen;
  let startMs = 0;
  let endMs = 0;
  for (let before = 0; before !== lines.length; ) {
    before = lines.length;
    startMs = Math.min(...lines.map((seg) => seg.start_ms));
    endMs = Math.max(...lines.map(endOf));
    lines = segments.filter((seg) => seg.start_ms < endMs && endOf(seg) > startMs);
  }
  // No line says what is between the passage and the lines around it. It may be words that were not understood.
  const earlier = segments.filter((seg) => endOf(seg) <= startMs).map(endOf);
  const later = segments.filter((seg) => seg.start_ms >= endMs).map((seg) => seg.start_ms);
  return { lines, startMs: Math.max(0, ...earlier), endMs: later.length > 0 ? Math.min(...later) : null };
}

/** The lines that are left, with the numbers that they have after `remove_passage`. */
export const withoutPassage = (segments: Segment[], { startMs, endMs }: Passage): Segment[] =>
  segments
    .filter((seg) => (endMs !== null && seg.start_ms >= endMs) || endOf(seg) <= startMs)
    .map((seg, idx) => ({ ...seg, idx }));

/** Whether both hold the same lines at the same times. */
export const sameLines = (a: Segment[], b: Segment[]): boolean =>
  a.length === b.length && a.every((seg, i) => seg.text === b[i].text && seg.start_ms === b[i].start_ms && seg.end_ms === b[i].end_ms);

/** The recordings from which something is being removed. */
const removing = new Set<string>();
const watchers = new Set<() => void>();
const setRemoving = (recordingId: string, on: boolean) => {
  if (on) removing.add(recordingId);
  else removing.delete(recordingId);
  watchers.forEach((fn) => fn());
};
export const isRemoving = (recordingId: string): boolean => removing.has(recordingId);
export function watchRemoving(fn: () => void): () => void {
  watchers.add(fn);
  return () => void watchers.delete(fn);
}
/** `passageSettled` has to follow. Until then no line of the recording may be changed: its number changes. */
export const passageStarted = (recordingId: string) => setRemoving(recordingId, true);

type Listener = (removed: Passage | null) => void;
const listeners = new Map<string, Set<Listener>>();

/** Called when a removal in this recording ended, also one that began before its page was opened. Null: it failed. */
export function onPassageSettled(recordingId: string, fn: Listener): () => void {
  const set = listeners.get(recordingId) ?? new Set();
  listeners.set(recordingId, set.add(fn));
  return () => {
    set.delete(fn);
    if (set.size === 0) listeners.delete(recordingId);
  };
}
export function passageSettled(recordingId: string, removed: Passage | null): void {
  listeners.get(recordingId)?.forEach((fn) => fn(removed));
  setRemoving(recordingId, false);
}
