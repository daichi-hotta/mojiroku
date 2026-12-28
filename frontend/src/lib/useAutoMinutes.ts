import { useEffect, useState } from "react";
import { AutoMinutes, type AutoMinutesDeps } from "@/lib/autoMinutes";
import { inflightSummary, isDetailOpen, isEditing, startSummary, subscribeInflight } from "@/lib/inflightSummaries";
import { shownSummaryModel } from "@/lib/summaryModel";
import {
  cancelSummarize,
  getRecording,
  getSettings,
  isSummarizeCancelled,
  summarize,
  summaryModelInfo,
  useJobUpdate,
} from "@/lib/tauri";

const deps: Omit<AutoMinutesDeps, "recordingNow" | "onDone"> = {
  isEditing,
  inflight: inflightSummary,
  getSettings,
  getRecording,
  modelReady: async (settings) =>
    shownSummaryModel(await summaryModelInfo(), settings.local_summary_model)?.downloaded ?? false,
  start: (id, transcript) => {
    const run = summarize(transcript, id, "minutes", true);
    startSummary(id, "minutes", run);
    return run;
  },
  cancel: cancelSummarize,
  isCancelled: isSummarizeCancelled,
};

/**
 * Makes the minutes of a recording once its transcript is ready, when the user switched this on (#603).
 * `recordingNow` and `onReady` keep their identity. `recording` says when to look at `recordingNow` again.
 */
export function useAutoMinutes(recording: boolean, recordingNow: () => boolean, onReady: (id: string) => void) {
  const [auto] = useState(
    () => new AutoMinutes({ ...deps, recordingNow, onDone: (id) => !isDetailOpen(id) && onReady(id) }),
  );
  useJobUpdate((u) => {
    if (u.kind === "transcribe" && u.status === "done") auto.add(u.recording_id);
  });
  useEffect(() => auto.update(), [auto, recording]);
  useEffect(() => subscribeInflight(() => auto.update()), [auto]);
}
