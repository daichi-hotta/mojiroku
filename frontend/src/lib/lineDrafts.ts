// Keep the text of a transcript line that is being corrected when its recording is left, for example because a
// recording was started or stopped from the menu bar (#630).

import { onLinesReplaced } from "@/lib/find";
import { normalizeSegmentText } from "@/lib/types";

export interface LineDraft {
  idx: number;
  /** The saved text the correction started from. */
  before: string;
  draft: string;
}

const drafts = new Map<string, LineDraft>();

// "Replace all" and its Undo change the saved text under a correction, also when the recording is not on the screen.
onLinesReplaced((recordingId, edits) => {
  const kept = drafts.get(recordingId);
  const edit = edits.find((e) => e.idx === kept?.idx);
  // A correction of an earlier transcript stays out of date.
  if (kept && edit && normalizeSegmentText(edit.before) === normalizeSegmentText(kept.before)) keepLineDraft(recordingId, { ...kept, before: normalizeSegmentText(edit.after) });
});

/** Remember the typed text of a recording. Text that changes nothing is forgotten. */
export function keepLineDraft(recordingId: string, { idx, before, draft }: LineDraft): void {
  if (draft === before) drafts.delete(recordingId);
  else drafts.set(recordingId, { idx, before, draft });
}

/** Forget the text after it was saved or cancelled. */
export function dropLineDraft(recordingId: string): void {
  drafts.delete(recordingId);
}

/** The kept text, unless the transcript has another text in that line now. */
export function lineDraft(recordingId: string, lines: { idx: number; text: string }[]): LineDraft | null {
  const kept = drafts.get(recordingId);
  return kept && lines.some((l) => l.idx === kept.idx && l.text === kept.before) ? kept : null;
}
