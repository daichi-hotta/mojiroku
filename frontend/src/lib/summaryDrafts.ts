// Keep the text of minutes that are being corrected by hand when their recording is left (#591).

export interface SummaryDraft {
  templateId: string;
  /** The saved text the correction started from. */
  before: string;
  draft: string;
}

const drafts = new Map<string, SummaryDraft>();

/** Remember the typed text of a recording. Text that changes nothing is forgotten. */
export function keepSummaryDraft(recordingId: string, { templateId, before, draft }: SummaryDraft): void {
  if (draft === before) drafts.delete(recordingId);
  else drafts.set(recordingId, { templateId, before, draft });
}

/** Forget the text after it was saved or cancelled. */
export function dropSummaryDraft(recordingId: string): void {
  drafts.delete(recordingId);
}

export const summaryDraft = (recordingId: string): SummaryDraft | null => drafts.get(recordingId) ?? null;
