import { useCallback, useEffect, useRef } from "react";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { sourceLine } from "@/lib/tauri";

// The digest uses the hook twice, so the count of clicks is shared.
let latest = 0;

/**
 * Open a recording at the line that a decision or a to-do comes from (#38). Without a fitting line
 * it opens as usual, and a message says so.
 */
export function useOpenSource() {
  const { navigate, toast } = useApp();
  const { t } = useI18n();
  const shown = useRef(true);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);
  return useCallback(
    async (recordingId: string, item: string) => {
      const click = ++latest;
      let line: number | null = null;
      let error: string | null = null;
      try {
        line = await sourceLine(recordingId, item);
      } catch (e) {
        error = translateError(e, t);
      }
      // Another click, or leaving the screen, makes a late result out of date.
      if (click !== latest || !shown.current) return;
      navigate({ view: "detail", id: recordingId, line: line ?? undefined });
      if (error) toast(error, "error");
      else if (line === null) toast(t.digest.noSource, "info");
    },
    [navigate, toast, t],
  );
}
