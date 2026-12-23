// 録音への質問と答え（#37）。答えには 1 分以上かかることがあるので、詳細画面を離れて戻っても
// 残るよう、inflightSummaries.ts と同じく画面の外で持つ。アプリを閉じると消える（保存しない）。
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
// やめた質問。質問した画面がもう無くても、開いている画面が入力欄に戻せるよう録音ごとに持つ。
const stopped = new Map<string, string>();
// 動いている質問の最後の ask://progress。引き出しが無い間も持ち、録音に戻ったとき順番待ちや DL の様子を出す。
const progress = new Map<string, Progress>();
let listening = false;
const listeners = new Set<() => void>();
let nextId = 1;

const notify = () => listeners.forEach((l) => l());

function update(recordingId: string, fn: (list: readonly AskEntry[]) => readonly AskEntry[]) {
  entries.set(recordingId, fn(asksOf(recordingId)));
  notify();
}

/** 質問が増えた・終わったときに呼ばれる（useSyncExternalStore 用）。戻り値で外す。 */
export function subscribeAsks(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

/** この録音の質問。何も変わらなければ同じ配列を返す。 */
export const asksOf = (recordingId: string): readonly AskEntry[] => entries.get(recordingId) ?? NONE;

export const isAsking = (recordingId: string): boolean => asksOf(recordingId).some((e) => e.state === "running");

export function useAsks(recordingId: string): readonly AskEntry[] {
  const get = useCallback(() => asksOf(recordingId), [recordingId]);
  return useSyncExternalStore(subscribeAsks, get);
}

/** この録音でやめた質問。無ければ null。 */
export const stoppedAskOf = (recordingId: string): string | null => stopped.get(recordingId) ?? null;

export function useStoppedAsk(recordingId: string): string | null {
  const get = useCallback(() => stoppedAskOf(recordingId), [recordingId]);
  return useSyncExternalStore(subscribeAsks, get);
}

/** やめた質問を忘れる（画面が入力欄に戻したあとに呼ぶ）。 */
export function clearStoppedAsk(recordingId: string): void {
  if (stopped.delete(recordingId)) notify();
}

/** この録音で動いている質問の最後の進捗。無ければ null。 */
export const askProgressOf = (recordingId: string): Progress | null => progress.get(recordingId) ?? null;

export function useAskProgress(recordingId: string): Progress | null {
  const get = useCallback(() => askProgressOf(recordingId), [recordingId]);
  return useSyncExternalStore(subscribeAsks, get);
}

/** 質問の文字数の上限（Rust の MAX_QUESTION_CHARS。chars() と同じく絵文字も 1 字と数える）。 */
export const MAX_QUESTION_CHARS = 500;

/** 上限を超えた分を切る。 */
export function clampQuestion(text: string): string {
  const chars = Array.from(text);
  return chars.length > MAX_QUESTION_CHARS ? chars.slice(0, MAX_QUESTION_CHARS).join("") : text;
}

function listenProgress() {
  if (listening) return;
  listening = true;
  void onAskProgress((p) => {
    // 終わった質問に遅れて届いた進捗は残さない。
    if (!p.recording_id || !isAsking(p.recording_id)) return;
    progress.set(p.recording_id, p);
    notify();
  });
}

/**
 * 質問を送る。空の質問や、同じ録音の質問が動いている間は何もしない。
 * やめたときは項目を消し、質問をこの録音のやめた質問として残す（useStoppedAsk で読む）。
 */
export async function ask(recordingId: string, question: string): Promise<void> {
  const q = question.trim();
  if (!q || isAsking(recordingId)) return;
  const id = nextId++;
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
