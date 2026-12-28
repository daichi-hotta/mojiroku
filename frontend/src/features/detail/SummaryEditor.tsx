import { editorKey } from "@/components/composite";
import { Button } from "@/components/ui";
import { useI18n } from "@/i18n";
import { hasShortcutKey } from "@/lib/platform";

/** Correct saved minutes as Markdown (#591). The parent keeps the draft, so it survives a change of tab. */
export function SummaryEditor({
  label,
  draft,
  changed,
  saving,
  onDraft,
  onSave,
  onCancel,
}: {
  label: string;
  draft: string;
  changed: boolean;
  saving: boolean;
  onDraft: (text: string) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="flex flex-col gap-2">
      <textarea
        autoFocus
        value={draft}
        readOnly={saving}
        onChange={(e) => onDraft(e.target.value)}
        onKeyDown={(e) => {
          const key = editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });
          if (key === "save" && hasShortcutKey(e)) {
            e.preventDefault();
            onSave();
          } else if (key === "cancel" && !changed && !saving) {
            e.preventDefault();
            onCancel();
          }
        }}
        aria-label={label}
        className="h-[60vh] w-full resize-y rounded-ctl border border-border-2 bg-surface-2 px-3 py-2 text-[14px] leading-relaxed text-ink"
      />
      <div className="flex gap-2">
        <Button size="sm" variant="primary" disabled={saving} onClick={onSave}>
          {t.common.save}
        </Button>
        <Button size="sm" variant="ghost" disabled={saving} onClick={onCancel}>
          {t.common.cancel}
        </Button>
      </div>
    </div>
  );
}
