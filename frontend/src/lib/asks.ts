// Keep slow answers in memory across navigation like inflightSummaries.ts. Clear on exit (#37).
import { useCallback, useSyncExternalStore } from "react";
import { askRecording, isAskCancelled, onAskProgress } from "@/lib/tauri";
import type { AskAnswer, Progress } from "@/lib/types";

export type AskEntry = { id: number; question: string } & (
  | { state: "running" }
  | { state: "answered"; answer: AskAnswer }
  | { state: "failed"; error: string }
);

const NONE: readonly AskEntry[] = [];
const entries = new Map<string, readonly AskEntry[]>();
// Keep canceled questions per recording for restoration by any open view.
const stopped = new Map<string, string>();
// Cache ask://progress while the drawer is closed.
const progress = new Map<string, Progress>();
let listening = false;
const listeners = new Set<() => void>();
let nextId = 1;

// Counts the removals of a passage per recording (ADR-0095).
const forgotten = new Map<string, number>();

const notify = () => listeners.forEach((l) => l());

function update(recordingId: string, fn: (list: readonly AskEntry[]) => readonly AskEntry[]) {
  entries.set(recordingId, fn(asksOf(recordingId)));
  notify();
}

/** Subscribe to question changes for useSyncExternalStore. Returns an unsubscribe function. */
export function subscribeAsks(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

/** Keep array identity until questions change. */
export const asksOf = (recordingId: string): readonly AskEntry[] => entries.get(recordingId) ?? NONE;

export const isAsking = (recordingId: string): boolean => asksOf(recordingId).some((e) => e.state === "running");

export function useAsks(recordingId: string): readonly AskEntry[] {
  const get = useCallback(() => asksOf(recordingId), [recordingId]);
  return useSyncExternalStore(subscribeAsks, get);
}

/** Canceled question or null. */
export const stoppedAskOf = (recordingId: string): string | null => stopped.get(recordingId) ?? null;

export function useStoppedAsk(recordingId: string): string | null {
  const get = useCallback(() => stoppedAskOf(recordingId), [recordingId]);
  return useSyncExternalStore(subscribeAsks, get);
}

/** Clear after restoring canceled input. */
export function clearStoppedAsk(recordingId: string): void {
  if (stopped.delete(recordingId)) notify();
}

/** Latest progress for the current question or null. */
export const askProgressOf = (recordingId: string): Progress | null => progress.get(recordingId) ?? null;

export function useAskProgress(recordingId: string): Progress | null {
  const get = useCallback(() => askProgressOf(recordingId), [recordingId]);
  return useSyncExternalStore(subscribeAsks, get);
}

/** Match the Rust question length limit. */
export const MAX_QUESTION_CHARS = 500;

/** Truncate excess characters. */
export function clampQuestion(text: string): string {
  const chars = Array.from(text);
  return chars.length > MAX_QUESTION_CHARS ? chars.slice(0, MAX_QUESTION_CHARS).join("") : text;
}

function listenProgress() {
  if (listening) return;
  listening = true;
  void onAskProgress((p) => {
    // Ignore late events for completed questions.
    if (!p.recording_id || !isAsking(p.recording_id)) return;
    progress.set(p.recording_id, p);
    notify();
  });
}

/** After a passage was removed: the answers can quote it. The backend cancels a question that is running. */
export function forgetAnswers(recordingId: string): void {
  forgotten.set(recordingId, (forgotten.get(recordingId) ?? 0) + 1);
  if (entries.has(recordingId)) update(recordingId, (list) => list.filter((e) => e.state === "running"));
}

/**
 * Reject blank questions or concurrent requests on this recording.
 */
export async function ask(recordingId: string, question: string): Promise<void> {
  const q = question.trim();
  if (!q || isAsking(recordingId)) return;
  const id = nextId++;
  const before = forgotten.get(recordingId);
  listenProgress();
  stopped.delete(recordingId);
  progress.delete(recordingId);
  update(recordingId, (list) => [...list, { id, question: q, state: "running" }]);
  const settle = (next: AskEntry | null) => {
    progress.delete(recordingId);
    update(recordingId, (list) => list.flatMap((e) => (e.id !== id ? [e] : next ? [next] : [])));
  };
  try {
    const answer = await askRecording(recordingId, q);
    // It was on its way when a passage was removed, and can quote it.
    if (forgotten.get(recordingId) !== before) throw "ask.cancelled";
    settle({ id, question: q, state: "answered", answer });
  } catch (e) {
    if (isAskCancelled(e)) {
      stopped.set(recordingId, q);
      settle(null);
      return;
    }
    settle({ id, question: q, state: "failed", error: String(e) });
  }
}
