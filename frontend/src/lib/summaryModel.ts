// この Mac が要約や質問に使うローカルモデル。設定画面と質問の引き出しが同じモデルを示すよう
// ここに置く（#423）。
import type { SummaryModelChoice, SummaryModelInfo } from "@/lib/tauri";

/**
 * 設定の `local_summary_model` で選んだモデル。選択肢に無い名前（空や古い名前）は自動扱いで、
 * core と同じく `auto` を返す。
 */
export function shownSummaryModel(
  info: SummaryModelInfo | null | undefined,
  localSummaryModel: string | undefined,
): SummaryModelChoice | undefined {
  return info?.choices.find((c) => c.file === localSummaryModel) ?? info?.auto;
}
