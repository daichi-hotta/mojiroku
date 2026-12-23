// Template ID and label helpers.
//
// Labels for export and print headings.

import { dicts } from "@/i18n";
import type { CustomTemplate, Lang, Summary } from "./types";

/** Resolve output headings with a fallback for unknown IDs.
 * Look up custom templates by ID.
 * Use output.templateLabels from the dictionary. */
export function templateLabel(
  id: string,
  lang: Lang,
  custom?: Pick<CustomTemplate, "id" | "name">[] | null,
): string {
  const o = dicts[lang].output;
  if (id.startsWith("custom:")) return custom?.find((c) => c.id === id)?.name ?? o.templateCustom;
  return (o.templateLabels as Record<string, string>)[id] ?? o.templateFallback;
}

/** Find the summary for a template. */
export function findSummary(
  summaries: Summary[],
  templateId: string,
): Summary | undefined {
  return summaries.find((s) => s.template_id === templateId);
}
