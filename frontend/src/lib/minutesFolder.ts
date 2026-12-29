// Keeps the files in the folder for minutes up to date (ADR-0092).
import { useEffect } from "react";
import type { AppApi } from "@/lib/app";
import { dicts, translateError, type Locale } from "@/i18n";
import { onSummarySaved } from "@/lib/inflightSummaries";
import { localDay, obsidianMarkdown } from "@/lib/share";
import {
  getRecording,
  getSettings,
  getTags,
  listSummaryTemplates,
  oweMinutesFile,
  owedMinutesFiles,
  saveMinutesFile,
  useJobUpdate,
} from "@/lib/tauri";

const listeners = new Set<(id: string, newMinutes: boolean) => void>();
const folderListeners = new Set<() => void>();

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

/** The folder was chosen or changed: what could not be written into the last one goes there. */
export function minutesFolderChosen(): void {
  folderListeners.forEach((fn) => fn());
}

async function save(id: string, appLang: Locale): Promise<void> {
  const { minutes_folder, language } = await getSettings();
  if (!minutes_folder) return;
  // Right after the start the app may not know the chosen language yet.
  const lang = language === "ja" || language === "en" ? language : appLang;
  const [detail, custom, tags] = await Promise.all([
    getRecording(id),
    // Only the headings need them, and the built-in ones work without.
    listSummaryTemplates().then((l) => l.custom, () => null),
    getTags(id),
  ]);
  if (!detail || detail.summaries.length === 0) return;
  await saveMinutesFile(id, localDay(detail.recording), obsidianMarkdown(detail, lang, custom, tags));
}

/** Writes what is still owed. The user was told of the failure then, so another one is without a word. */
async function catchUp(lang: Locale): Promise<void> {
  // One file that cannot be written must not keep the others waiting.
  for (const id of await owedMinutesFiles()) await save(id, lang).catch(() => {});
}

/** Saves one after the other, so that an older text never comes last. */
let last: Promise<unknown> = Promise.resolve();
const queue = (work: () => Promise<unknown>) => {
  last = last.then(work).catch(() => {});
};

/** Used once, by the app. */
export function useMinutesFolder(lang: Locale, toast: AppApi["toast"]): void {
  useEffect(() => {
    const t = dicts[lang];
    const changed = (id: string, newMinutes: boolean) => {
      // At once: the queue may be long, and the app may quit before the turn of this recording.
      const owed = oweMinutesFile(id, newMinutes);
      owed.catch(() => {}); // said below, when its turn comes
      queue(async () => {
        try {
          await owed;
          await save(id, lang);
        } catch (e) {
          toast(t.integrations.folder.saveFailed(translateError(e, t)), "error");
          return;
        }
        await catchUp(lang);
      });
    };
    const chosen = () => queue(() => catchUp(lang));
    listeners.add(changed);
    folderListeners.add(chosen);
    const stop = onSummarySaved((id) => changed(id, true));
    return () => {
      listeners.delete(changed);
      folderListeners.delete(chosen);
      stop();
    };
  }, [toast, lang]);
  useEffect(() => {
    const open = localStorage.getItem(OPEN_KEY);
    localStorage.removeItem(OPEN_KEY);
    if (open) queue(() => oweMinutesFile(open, false));
    queue(() => catchUp(lang));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // A title, speakers or a new transcript, made in the background.
  useJobUpdate((u) => {
    if (u.status === "done") recordingChanged(u.recording_id);
  });
}
