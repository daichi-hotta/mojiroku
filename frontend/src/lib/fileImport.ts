// Files being added on Home. This outlives the screen: copying several files takes a while.
import { useEffect, useSyncExternalStore } from "react";

let adding = false;
let homes = 0;
const listeners = new Set<() => void>();

const subscribe = (fn: () => void) => {
  listeners.add(fn);
  return () => void listeners.delete(fn);
};

export const isAddingFiles = () => adding;

export function setAddingFiles(value: boolean): void {
  adding = value;
  listeners.forEach((fn) => fn());
}

/** Whether Home is on screen, also when the user left it and came back meanwhile. */
export const isHomeOpen = () => homes > 0;

/** Whether files are being added. For Home, which counts as open while it uses this. */
export function useAddingFiles(): boolean {
  useEffect(() => {
    homes += 1;
    return () => {
      homes -= 1;
    };
  }, []);
  return useSyncExternalStore(subscribe, isAddingFiles);
}
