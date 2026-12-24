import { useCallback, useEffect, useRef } from "react";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { sourceLine } from "@/lib/tauri";

/**
 * Open a recording at the line that a decision or a to-do comes from (#38). Without a fitting line
 * it opens as usual, and a message says so.
 */
export function useOpenSource() {
  const { navigate, toast } = useApp();
  const { t } = useI18n();
  // Another click, or leaving the screen, makes a late result out of date.
  const latest = useRef(0);
  useEffect(
    () => () => {
      latest.current += 1;
    },
    [],
  );
  return useCallback(
    async (recordingId: string, item: string) => {
      const click = ++latest.current;
      let line: number | null = null;
      let error: string | null = null;
      try {
        line = await sourceLine(recordingId, item);
      } catch (e) {
        error = translateError(e, t);
      }
      if (click !== latest.current) return;
      navigate({ view: "detail", id: recordingId, line: line ?? undefined });
      if (error) toast(error, "error");
      else if (line === null) toast(t.digest.noSource, "info");
    },
    [navigate, toast, t],
  );
}
