// The one backup or return that runs, and the backup that waits for an answer. Both stay when the settings are
// left, so they are not kept in a view.
import { useSyncExternalStore } from "react";
import { onBackupProgress, type MissingRecordings } from "@/lib/tauri";

export interface BackupWork {
  kind: "make" | "open" | "restore";
  /** Bytes. `total` is 0 until the copying of audio begins. */
  done: number;
  total: number;
}

let work: BackupWork | null = null;
let found: MissingRecordings | null = null;
const listeners = new Set<() => void>();
const set = (next: BackupWork | null) => {
  work = next;
  listeners.forEach((fn) => fn());
};

const subscribe = (fn: () => void) => {
  listeners.add(fn);
  return () => void listeners.delete(fn);
};

export const useBackupWork = () => useSyncExternalStore(subscribe, () => work);

/** What the chosen backup has that is not here, until the user says what to do with it. */
export const useFoundBackup = () => useSyncExternalStore(subscribe, () => found);
export const setFoundBackup = (next: MissingRecordings | null) => {
  found = next;
  listeners.forEach((fn) => fn());
};

const restoredListeners = new Set<() => void>();
/** Called when recordings came back, for lists that were opened meanwhile. */
export const onRestored = (fn: () => void) => {
  restoredListeners.add(fn);
  return () => void restoredListeners.delete(fn);
};
export const recordingsRestored = () => restoredListeners.forEach((fn) => fn());

/** Does nothing while another one runs. */
export async function runBackupWork(kind: BackupWork["kind"], run: () => Promise<void>): Promise<void> {
  if (work) return;
  set({ kind, done: 0, total: 0 });
  const stop = onBackupProgress(({ done, total }) => work && set({ kind, done, total: total ?? 0 }));
  try {
    await run();
  } finally {
    set(null);
    void stop.then((un) => un(), () => {});
  }
}
