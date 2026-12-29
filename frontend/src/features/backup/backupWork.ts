// The one backup or return that runs. It goes on when the settings are left, so it is not kept in a view.
import { useSyncExternalStore } from "react";
import { onBackupProgress } from "@/lib/tauri";

export interface BackupWork {
  kind: "make" | "restore";
  /** Bytes. `total` is 0 until the copying of audio begins. */
  done: number;
  total: number;
}

let work: BackupWork | null = null;
const listeners = new Set<() => void>();
const set = (next: BackupWork | null) => {
  work = next;
  listeners.forEach((fn) => fn());
};

export const useBackupWork = () =>
  useSyncExternalStore(
    (fn) => {
      listeners.add(fn);
      return () => void listeners.delete(fn);
    },
    () => work,
  );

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
