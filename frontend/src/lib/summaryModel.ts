// Local model for summaries and questions.
import type { SummaryModelChoice, SummaryModelInfo } from "@/lib/tauri";

/**
 * Read the configured local summary model.
 */
export function shownSummaryModel(
  info: SummaryModelInfo | null | undefined,
  localSummaryModel: string | undefined,
): SummaryModelChoice | undefined {
  return info?.choices.find((c) => c.file === localSummaryModel) ?? info?.auto;
}
