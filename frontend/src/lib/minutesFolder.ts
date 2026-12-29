// Keeps the files in the folder for minutes up to date (ADR-0092).
import { useEffect } from "react";
import type { AppApi } from "@/lib/app";
import { dicts, translateError, type Locale } from "@/i18n";
import { isDetailOpen, onSummarySaved } from "@/lib/inflightSummaries";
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
  type OwedMinutes,
} from "@/lib/tauri";

const listeners = new Set<(id: string, newMinutes: boolean) => void>();
const folderListeners = new Set<() => void>();

/** The recording may differ from its file now. `newMinutes`: the user made or corrected its minutes. */
export function recordingChanged(id: string, newMinutes = false): void {
  listeners.forEach((fn) => fn(id, newMinutes));
}

/** For a change from the page of a recording. It can end after the page was left, which wrote the file. */
export function changedOnPage(id: string): void {
  if (!isDetailOpen(id)) recordingChanged(id);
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

async function save({ recording_id: id, revision, date }: OwedMinutes, appLang: Locale): Promise<void> {
  const { language } = await getSettings();
  // Right after the start the app may not know the chosen language yet.
  const lang = language === "ja" || language === "en" ? language : appLang;
  const [detail, custom, tags] = await Promise.all([
    getRecording(id),
    // Only the headings need them, and the built-in ones work without.
    listSummaryTemplates().then((l) => l.custom, () => null),
    getTags(id),
  ]);
  if (!detail || detail.summaries.length === 0) return;
  // A file keeps its day, also when the user travels.
  const day = date ?? localDay(detail.recording);
  await saveMinutesFile(id, revision, day, obsidianMarkdown(detail, lang, custom, tags, day));
}

/** Writes the minutes of these recordings, also those from before the folder was chosen. The errors, if any. */
export async function saveToFolder(ids: string[], lang: Locale): Promise<unknown[]> {
  const errors: unknown[] = [];
  await queue(async () => {
    for (const id of ids) {
      try {
        await oweMinutesFile(id, true);
        const own = (await owedMinutesFiles()).find((o) => o.recording_id === id);
        if (own) await save(own, lang);
      } catch (e) {
        errors.push(e);
      }
    }
  });
  return errors;
}

/** Writes the file of `id`, and then what is still owed. Fails only for `id`: the user was told of the others. */
async function saveOwed(lang: Locale, id?: string): Promise<void> {
  const owed = await owedMinutesFiles();
  const own = owed.find((o) => o.recording_id === id);
  if (own) await save(own, lang);
  // One file that cannot be written must not keep the others waiting.
  for (const other of owed) if (other !== own) await save(other, lang).catch(() => {});
}

/** Saves one after the other, so that an older text never comes last. */
let last: Promise<unknown> = Promise.resolve();
const queue = (work: () => Promise<unknown>) => (last = last.then(work).catch(() => {}));

/** Used once, by the app. */
export function useMinutesFolder(lang: Locale, toast: AppApi["toast"]): void {
  useEffect(() => {
    const t = dicts[lang];
    const changed = (id: string, newMinutes: boolean) => {
      // At once: the queue may be long, and the app may quit before the turn of this recording.
      const owed = oweMinutesFile(id, newMinutes);
      owed.catch(() => {}); // said below, when its turn comes
      void queue(async () => {
        try {
          await owed;
          await saveOwed(lang, id);
        } catch (e) {
          toast(t.integrations.folder.saveFailed(translateError(e, t)), "error");
        }
      });
    };
    const chosen = () => void queue(() => saveOwed(lang));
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
    if (open) void queue(() => oweMinutesFile(open, false));
    void queue(() => saveOwed(lang));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // A title, speakers or a new transcript, made in the background.
  useJobUpdate((u) => {
    if (u.status === "done") recordingChanged(u.recording_id);
  });
}
