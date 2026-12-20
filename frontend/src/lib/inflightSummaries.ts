// その場で作っている議事録・要約（ローカルのとき）。詳細画面を離れて戻っても、作っている途中だと
// 分かるように、画面の外で持つ（DetailView は録音ごとに key で作り直されるため）。
import type { Summary } from "@/lib/types";

export interface InflightSummary {
  templateId: string;
  run: Promise<Summary>;
  /** 順番待ちを抜けたあとに届いた最後の段階（download_llm か summarize）。 */
  stage?: string;
}

const runs = new Map<string, InflightSummary>();
const listeners = new Set<() => void>();
const notify = () => listeners.forEach((fn) => fn());

/** 生成が始まった・終わったときに呼ばれる（useSyncExternalStore 用）。戻り値で外す。 */
export function subscribeInflight(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
const openDetails = new Map<string, number>();

/** 作り始めた生成を登録する。終わると（成功でも失敗でも）自動で外れる。 */
export function startSummary(recordingId: string, templateId: string, run: Promise<Summary>): InflightSummary {
  const entry = { templateId, run };
  // 入れ直すと末尾に並ぶ（Map は最初に入れた順を保つため、いったん外す）。
  runs.delete(recordingId);
  runs.set(recordingId, entry);
  notify();
  const clear = () => {
    if (runs.get(recordingId) !== entry) return;
    runs.delete(recordingId);
    notify();
  };
  run.then(clear, clear);
  return entry;
}

export const inflightSummary = (recordingId: string): InflightSummary | null => runs.get(recordingId) ?? null;

/** いちばん先に始めた生成がこの録音か（重い処理は 1 つずつ動くので、後の生成は待っている）。 */
export function isOldestInflight(recordingId: string): boolean {
  const first = runs.keys().next();
  return first.done || first.value === recordingId;
}

/**
 * summarize://progress を受けたときに呼ぶ。この進捗は録音を区別しないが、重い処理は 1 つずつ動くので、
 * 順番待ち以外の段階はいちばん先に始めた生成のもの。その生成が始まったことを覚えておく。
 */
export function noteSummaryProgress(stage: string): void {
  const first = runs.values().next();
  if (first.done || stage === "queued") return;
  first.value.stage = stage;
}

/**
 * この録音の画面に映してよい進捗か。始まったあとに届く順番待ちは、後から始めた別の録音の生成のもの。
 * 生成に入ったあとのモデルのダウンロードも同じ。
 */
export function isOwnSummaryProgress(recordingId: string, stage: string): boolean {
  const own = runs.get(recordingId)?.stage;
  if (!own) return true;
  if (stage === "queued") return false;
  if (stage === "download_llm") return own === "download_llm";
  return true;
}

/** 詳細画面が開いている間だけ数える。戻り値で閉じる。 */
export function markDetailOpen(recordingId: string): () => void {
  openDetails.set(recordingId, (openDetails.get(recordingId) ?? 0) + 1);
  return () => {
    const n = (openDetails.get(recordingId) ?? 1) - 1;
    if (n > 0) openDetails.set(recordingId, n);
    else openDetails.delete(recordingId);
  };
}

export const isDetailOpen = (recordingId: string): boolean => (openDetails.get(recordingId) ?? 0) > 0;
