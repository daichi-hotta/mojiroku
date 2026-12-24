import { useCallback } from "react";
import { useApp } from "@/lib/app";
import { sourceLine } from "@/lib/tauri";

/**
 * Open a recording at the line that a decision or a to-do comes from (#38). Without a fitting line
 * it opens as usual, and the result is false.
 */
export function useOpenSource() {
  const { navigate } = useApp();
  return useCallback(
    async (recordingId: string, item: string) => {
      const line = await sourceLine(recordingId, item).catch(() => null);
      navigate({ view: "detail", id: recordingId, line: line ?? undefined });
      return line !== null;
    },
    [navigate],
  );
}
