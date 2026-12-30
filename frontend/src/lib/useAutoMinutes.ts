import { useEffect, useState } from "react";
import { AutoMinutes, type AutoMinutesDeps } from "@/lib/autoMinutes";
import { inflightSummary, isEditing, startSummary, subscribeInflight } from "@/lib/inflightSummaries";
import { isRemoving, watchRemoving } from "@/features/detail/passage";
import { shownSummaryModel } from "@/lib/summaryModel";
import {
  cancelSummarize,
  gaveWay,
  getRecording,
  getSettings,
  isSummarizeCancelled,
  summarize,
  summaryModelInfo,
  useJobUpdate,
} from "@/lib/tauri";

const deps: Omit<AutoMinutesDeps, "recordingNow" | "onDone" | "onFailed"> = {
  // Minutes would stop a passage from being removed, also after its page was left.
  isEditing: (id) => isEditing(id) || isRemoving(id),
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
  gaveWay,
};

/**
 * Makes the minutes of a recording once its transcript is ready, when the user switched this on (#603).
 * `recordingNow` and `onEnd` keep their identity. `recording` says when to look at `recordingNow` again.
 */
export function useAutoMinutes(
  recording: boolean,
  recordingNow: () => boolean,
  onEnd: (id: string, made: boolean) => void,
) {
  const [auto] = useState(() => {
    return new AutoMinutes({
      ...deps,
      recordingNow,
      onDone: (id) => onEnd(id, true),
      onFailed: (id) => onEnd(id, false),
    });
  });
  useJobUpdate((u) => {
    if (u.kind === "transcribe" && u.status === "done") auto.add(u.recording_id);
    else if (u.status !== "running") auto.update();
  });
  useEffect(() => auto.update(), [auto, recording]);
  useEffect(() => subscribeInflight(() => auto.update()), [auto]);
  useEffect(() => watchRemoving(() => auto.update()), [auto]);
}
