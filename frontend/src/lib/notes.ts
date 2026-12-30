// What the user writes by hand to a recording (Issue #644). A text that is not saved yet, or could not
// be, stays here, so it is there again when its page opens again.
import { getRecordingNote, setRecordingNote } from "@/lib/tauri";

/** As in Rust, which counts characters. The browser counts some of them twice, so it stops earlier. */
export const MAX_NOTE_CHARS = 20_000;

const unsaved = new Map<string, string>();
const waiting = new Map<string, () => void>();
let queue: Promise<unknown> = Promise.resolve();

export const writeNote = (recordingId: string, text: string) => void unsaved.set(recordingId, text);

export const noteIsSaved = (recordingId: string) => !unsaved.has(recordingId);

/** Calls it once, after the text that is not saved now was. */
export const whenSaved = (recordingId: string, call: () => void) => void waiting.set(recordingId, call);

/** One save after the other, so the last text wins. Rejects with the error of Rust. */
export function saveNote(recordingId: string): Promise<void> {
  const save = queue.then(async () => {
    const text = unsaved.get(recordingId);
    if (text === undefined) return;
    try {
      await setRecordingNote(recordingId, text);
    } catch (e) {
      // Nothing is left to write to.
      if (!String(e).endsWith("error.recording.not_found")) throw e;
    }
    if (unsaved.get(recordingId) !== text) return;
    unsaved.delete(recordingId);
    waiting.get(recordingId)?.();
    waiting.delete(recordingId);
  });
  queue = save.catch(() => {});
  return save;
}

export const readNote = async (recordingId: string): Promise<string> =>
  unsaved.get(recordingId) ?? (await getRecordingNote(recordingId));
