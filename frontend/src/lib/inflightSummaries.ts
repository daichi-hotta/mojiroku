// Track local summaries across navigation.
import type { Summary } from "@/lib/types";

export interface InflightSummary {
  templateId: string;
  run: Promise<Summary>;
}

const runs = new Map<string, InflightSummary>();
const listeners = new Set<() => void>();
const notify = () => listeners.forEach((fn) => fn());

/** Subscribe to generation changes. */
export function subscribeInflight(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
const openDetails = new Map<string, number>();

/** Register generation until completion or failure. */
export function startSummary(recordingId: string, templateId: string, run: Promise<Summary>): InflightSummary {
  const entry = { templateId, run };
  // Reinsert to move to the end of Map iteration order.
  runs.delete(recordingId);
  runs.set(recordingId, entry);
  notify();
  const clear = () => {
    if (runs.get(recordingId) !== entry) return;
    runs.delete(recordingId);
    notify();
  };
  run.then(clear, clear);
  run.then(() => savedListeners.forEach((fn) => fn(recordingId))).catch(() => undefined);
  return entry;
}

const savedListeners = new Set<(recordingId: string) => void>();

/** Called when any summary has been saved, for lists that show summaries or to-dos of all recordings. */
export function onSummarySaved(fn: (recordingId: string) => void): () => void {
  savedListeners.add(fn);
  return () => savedListeners.delete(fn);
}

export const inflightSummary = (recordingId: string): InflightSummary | null => runs.get(recordingId) ?? null;

/** Check whether this recording started first. */
export function isOldestInflight(recordingId: string): boolean {
  const first = runs.keys().next();
  return first.done || first.value === recordingId;
}

/** Count mounted detail views until cleanup. */
export function markDetailOpen(recordingId: string): () => void {
  openDetails.set(recordingId, (openDetails.get(recordingId) ?? 0) + 1);
  return () => {
    const n = (openDetails.get(recordingId) ?? 1) - 1;
    if (n > 0) openDetails.set(recordingId, n);
    else openDetails.delete(recordingId);
  };
}

const editing = new Set<string>();

/** Something in this recording is being corrected by hand, until cleanup. Tells the subscribers too. */
export function markEditing(recordingId: string): () => void {
  editing.add(recordingId);
  return () => {
    editing.delete(recordingId);
    notify();
  };
}

export const isEditing = (recordingId: string): boolean => editing.has(recordingId);

export const isDetailOpen = (recordingId: string): boolean => (openDetails.get(recordingId) ?? 0) > 0;

// Notify mounted details after undo.
const restoredListeners = new Map<string, Set<(summary: Summary) => void>>();

/** Subscribe to restored versions for this recording. */
export function onSummaryRestored(recordingId: string, fn: (summary: Summary) => void): () => void {
  const set = restoredListeners.get(recordingId) ?? new Set();
  set.add(fn);
  restoredListeners.set(recordingId, set);
  return () => {
    set.delete(fn);
    if (set.size === 0) restoredListeners.delete(recordingId);
  };
}

export function summaryRestored(recordingId: string, summary: Summary): void {
  restoredListeners.get(recordingId)?.forEach((fn) => fn(summary));
}
