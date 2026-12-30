// The search in a transcript, and replacing what it marks (#111, #621).
import type { Segment } from "@/lib/types";

/** Finds the words in any letter case, with signs as plain text. Null without words. */
function pattern(words: string): RegExp | null {
  const plain = words.trim().replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return plain ? new RegExp(plain, "giu") : null;
}

/** Where the words stand in the text, as `[start, end]`. */
export function placesOf(text: string, words: string): [number, number][] {
  const found = pattern(words);
  return found ? Array.from(text.matchAll(found), (m) => [m.index, m.index + m[0].length]) : [];
}

/** The `idx` of the lines that contain the words. */
export const linesWith = (segments: Segment[], words: string): number[] =>
  segments.filter((s) => placesOf(s.text, words).length > 0).map((s) => s.idx);

/** The lines that change when every marked place gets the new text. Spaces around it do not count, as in the search. */
export function replaceEdits(segments: Segment[], words: string, replacement: string) {
  const found = pattern(words);
  const to = replacement.trim();
  if (!found || !to) return [];
  return segments
    .map(({ idx, text }) => ({ idx, before: text, after: text.replace(found, () => to) }))
    .filter((e) => e.after !== e.before);
}

type Listener = (recordingId: string, edits: ReturnType<typeof replaceEdits>) => void;
const listeners = new Set<Listener>();
/** Called when lines were replaced. An Undo can come after its recording was left and opened again. */
export const onLinesReplaced = (fn: Listener) => (listeners.add(fn), () => void listeners.delete(fn));
export const linesReplaced: Listener = (recordingId, edits) => listeners.forEach((fn) => fn(recordingId, edits));
