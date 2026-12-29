// The offer to register corrected words as terms, in the dictation history and in a transcript (#625).
import { useState } from "react";
import { PlusIcon, XIcon } from "@/components/icons";
import { Button, IconButton } from "@/components/ui";
import { termsMayBeCut } from "@/features/settings/components/Terms";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { changeTerms, getSettings } from "@/lib/tauri";
import { effectiveTranscribeLanguage } from "@/lib/types";

/** One button for each word. The parent keeps the words and takes a word out once it is saved. */
export function TermOffer({ terms, onAdded, onClose, className }: {
  terms: string[];
  onAdded: (term: string) => void;
  onClose: () => void;
  className?: string;
}) {
  const { t } = useI18n();
  const { toast } = useApp();
  const td = t.dictation;
  const [saving, setSaving] = useState(false);

  const addTerm = async (term: string) => {
    if (saving) return;
    setSaving(true);
    try {
      const settings = await getSettings();
      const dictionary = [...new Set([...settings.dictionary, term])];
      if (dictionary.length > settings.dictionary.length) await changeTerms(settings.dictionary, dictionary);
      onAdded(term);
      if (termsMayBeCut(dictionary, effectiveTranscribeLanguage(settings))) toast(td.termAddedLong(term));
      else toast(td.termAdded(term), "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div role="group" aria-label={td.termsHint} className={className}>
      <div className="flex items-center gap-1 text-[12px] text-muted">
        {td.termsHint}
        <IconButton label={t.common.close} className="h-7 w-7 text-dim" onClick={onClose}><XIcon size={14} /></IconButton>
      </div>
      <div className="mt-1 flex flex-wrap gap-2">
        {terms.map((term) => (
          <Button
            key={term}
            size="sm"
            icon={<PlusIcon size={14} />}
            disabled={saving}
            aria-label={td.addTerm(term)}
            onClick={() => void addTerm(term)}
          >
            {term}
          </Button>
        ))}
      </div>
    </div>
  );
}
