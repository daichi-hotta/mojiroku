// Dictation into other apps on its own page (#485, ADR-0065).
import { useI18n } from "@/i18n";
import { Dictation } from "@/features/settings/components/Dictation";

export function DictationView() {
  const { t } = useI18n();
  return (
    <div className="min-w-0 px-8 py-6">
      <div className="mx-auto max-w-[640px] pb-6">
        <h1 className="text-[15px] font-bold text-ink">{t.settings.dictation.group}</h1>
        <Dictation />
      </div>
    </div>
  );
}
