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

const listeners = new Set<(ids: string[], newMinutes: boolean) => void>();
const folderListeners = new Set<() => void>();

/** A recording may differ from its file now. `newMinutes`: the user made or corrected its minutes. */
export function recordingChanged(id: string | string[], newMinutes = false): void {
  const ids = typeof id === "string" ? [id] : id;
  if (ids.length > 0) listeners.forEach((fn) => fn(ids, newMinutes));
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

/** `saved`: the folder has the file now. `gone`: the recording was deleted meanwhile. */
type Outcome = "saved" | "unsaved" | "no-minutes" | "gone";

async function save({ recording_id: id, revision, date }: OwedMinutes, appLang: Locale): Promise<Outcome> {
  const { language } = await getSettings();
  // Right after the start the app may not know the chosen language yet.
  const lang = language === "ja" || language === "en" ? language : appLang;
  const [detail, custom, tags] = await Promise.all([
    getRecording(id),
    // Only the headings need them, and the built-in ones work without.
    listSummaryTemplates().then((l) => l.custom, () => null),
    getTags(id),
  ]);
  if (!detail) return "gone";
  if (detail.summaries.length === 0) return "no-minutes";
  // A file keeps its day, also when the user travels.
  const day = date ?? localDay(detail.recording);
  return (await saveMinutesFile(id, revision, day, obsidianMarkdown(detail, lang, custom, tags, day))) ? "saved" : "unsaved";
}

async function saveNow(id: string, lang: Locale): Promise<Outcome> {
  // Again, because a save that was waiting before this one may have written it. The answer has to be true now.
  await oweMinutesFile(id, true);
  const own = (await owedMinutesFiles()).find((o) => o.recording_id === id);
  if (own) return save(own, lang);
  // Nothing is owed without a folder either.
  if (!(await getSettings()).minutes_folder) throw "error.minutes_folder.none";
  return "gone";
}

/** Writes the minutes of these recordings, also those from before the folder was chosen. `gone`: deleted meanwhile. */
export async function saveToFolder(ids: string[], lang: Locale): Promise<{ saved: number; gone: number; errors: unknown[] }> {
  const errors: unknown[] = [];
  let saved = 0;
  let gone = 0;
  // All at once, so that quitting loses none. A failure shows below.
  await Promise.allSettled(ids.map((id) => oweMinutesFile(id, true)));
  await queue(async () => {
    for (const id of ids) {
      try {
        // Once more when a job changed the recording while its text was read.
        let outcome = await saveNow(id, lang);
        if (outcome === "unsaved") outcome = await saveNow(id, lang);
        if (outcome === "unsaved") throw "error.minutes_folder.write";
        if (outcome === "saved") saved++;
        if (outcome === "gone") gone++;
      } catch (e) {
        errors.push(e);
      }
    }
  });
  return { saved, gone, errors };
}

/** Writes all that is owed. Fails with the first error of `ids`: the user was told of the others before. */
async function saveOwed(lang: Locale, ids: string[] = []): Promise<void> {
  const errors: unknown[] = [];
  // One file that cannot be written must not keep the others waiting.
  for (const owed of await owedMinutesFiles()) {
    try {
      await save(owed, lang);
    } catch (e) {
      if (ids.includes(owed.recording_id)) errors.push(e);
    }
  }
  if (errors.length > 0) throw errors[0];
}

/** Saves one after the other, so that an older text never comes last. */
let last: Promise<unknown> = Promise.resolve();
const queue = (work: () => Promise<unknown>) => (last = last.then(work).catch(() => {}));

/** Used once, by the app. */
export function useMinutesFolder(lang: Locale, toast: AppApi["toast"]): void {
  useEffect(() => {
    const t = dicts[lang];
    const changed = (ids: string[], newMinutes: boolean) => {
      // At once: the queue may be long, and the app may quit before the turn of these recordings.
      const owed = Promise.all(ids.map((id) => oweMinutesFile(id, newMinutes)));
      owed.catch(() => {}); // said below, when its turn comes
      void queue(async () => {
        try {
          await owed;
          await saveOwed(lang, ids);
        } catch (e) {
          toast(t.integrations.folder.saveFailed(translateError(e, t)), "error");
        }
      });
    };
    const chosen = () => void queue(() => saveOwed(lang));
    listeners.add(changed);
    folderListeners.add(chosen);
    const stop = onSummarySaved((id) => changed([id], true));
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
