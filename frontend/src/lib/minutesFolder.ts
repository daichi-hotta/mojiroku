// Keeps the files in the folder for minutes up to date (ADR-0092).
import { useEffect } from "react";
import type { AppApi } from "@/lib/app";
import { dicts, translateError, type Locale } from "@/i18n";
import { onSummarySaved } from "@/lib/inflightSummaries";
import { obsidianMarkdown } from "@/lib/share";
import {
  getRecording,
  getSettings,
  listSummaryTemplates,
  owedMinutesFiles,
  saveMinutesFile,
  useJobUpdate,
} from "@/lib/tauri";

const listeners = new Set<(id: string, newMinutes: boolean) => void>();

/** The recording may differ from its file now. `newMinutes`: the user made or corrected its minutes. */
export function recordingChanged(id: string, newMinutes = false): void {
  listeners.forEach((fn) => fn(id, newMinutes));
}

/** The recording whose page is open. Quitting does not leave the page, so the next start looks here. */
const OPEN_KEY = "mojiroku.minutesFolder.open";

/** Call it when the page of a recording opens, and the result when it closes. */
export function recordingOpened(id: string): () => void {
  localStorage.setItem(OPEN_KEY, id);
  return () => {
    if (localStorage.getItem(OPEN_KEY) === id) localStorage.removeItem(OPEN_KEY);
    recordingChanged(id);
  };
}

/** Whether there is a folder. */
async function save(id: string, newMinutes: boolean, appLang: Locale): Promise<boolean> {
  const { minutes_folder, language } = await getSettings();
  if (!minutes_folder) return false;
  // Right after the start the app may not know the chosen language yet.
  const lang = language === "ja" || language === "en" ? language : appLang;
  const [detail, custom] = await Promise.all([
    getRecording(id),
    // Only the headings need them, and the built-in ones work without.
    listSummaryTemplates().then((l) => l.custom, () => null),
  ]);
  if (detail && detail.summaries.length > 0) {
    await saveMinutesFile(id, obsidianMarkdown(detail, lang, custom), newMinutes);
  }
  return true;
}

/** Writes what could not be written before. The user was told then, so it fails without a word. */
async function catchUp(lang: Locale): Promise<void> {
  for (const id of await owedMinutesFiles()) await save(id, false, lang);
}

/** Saves one after the other, so that an older text never comes last. */
let last: Promise<unknown> = Promise.resolve();
const queue = (work: () => Promise<unknown>) => {
  last = last.then(work);
};

/** Used once, by the app. */
export function useMinutesFolder(lang: Locale, toast: AppApi["toast"]): void {
  useEffect(() => {
    const t = dicts[lang];
    const changed = (id: string, newMinutes: boolean) =>
      queue(async () => {
        try {
          if (!(await save(id, newMinutes, lang))) return;
        } catch (e) {
          toast(t.integrations.folder.saveFailed(translateError(e, t)), "error");
          return;
        }
        await catchUp(lang).catch(() => {});
      });
    listeners.add(changed);
    const stop = onSummarySaved((id) => changed(id, true));
    return () => {
      listeners.delete(changed);
      stop();
    };
  }, [toast, lang]);
  useEffect(() => {
    const open = localStorage.getItem(OPEN_KEY);
    localStorage.removeItem(OPEN_KEY);
    if (open) queue(() => save(open, false, lang).catch(() => {}));
    queue(() => catchUp(lang).catch(() => {}));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // A title, speakers or a new transcript, made in the background.
  useJobUpdate((u) => {
    if (u.status === "done") recordingChanged(u.recording_id);
  });
}
