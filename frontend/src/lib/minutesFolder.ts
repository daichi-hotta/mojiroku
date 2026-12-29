// Keeps the files in the folder for minutes up to date (ADR-0092).
import { useEffect } from "react";
import type { AppApi } from "@/lib/app";
import { dicts, translateError, type Locale } from "@/i18n";
import { onSummarySaved } from "@/lib/inflightSummaries";
import { obsidianMarkdown } from "@/lib/share";
import { getRecording, getSettings, listSummaryTemplates, saveMinutesFile, useJobUpdate } from "@/lib/tauri";

const listeners = new Set<(id: string, newMinutes: boolean) => void>();

/** The recording may differ from its file now. `newMinutes`: the user made or corrected its minutes. */
export function recordingChanged(id: string, newMinutes = false): void {
  listeners.forEach((fn) => fn(id, newMinutes));
}

async function save(id: string, newMinutes: boolean, lang: Locale): Promise<void> {
  if (!(await getSettings()).minutes_folder) return;
  const [detail, templates] = await Promise.all([getRecording(id), listSummaryTemplates()]);
  if (!detail || detail.summaries.length === 0) return;
  await saveMinutesFile(id, obsidianMarkdown(detail, lang, templates.custom), newMinutes);
}

/** Saves one after the other, so that an older text never comes last. Used once, by the app. */
export function useMinutesFolder(lang: Locale, toast: AppApi["toast"]): void {
  useEffect(() => {
    const t = dicts[lang];
    let last = Promise.resolve();
    const changed = (id: string, newMinutes: boolean) => {
      last = last
        .then(() => save(id, newMinutes, lang))
        .catch((e) => {
          toast(t.integrations.folder.saveFailed(translateError(e, t)), "error");
        });
    };
    listeners.add(changed);
    const stop = onSummarySaved((id) => changed(id, true));
    return () => {
      listeners.delete(changed);
      stop();
    };
  }, [toast, lang]);
  // A title, speakers or a new transcript, made in the background.
  useJobUpdate((u) => {
    if (u.status === "done") recordingChanged(u.recording_id);
  });
}
