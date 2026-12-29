// Actions for the recordings chosen in the history (#637). It stays visible while the list scrolls.
import { useI18n } from "@/i18n";
import { Button, Spinner } from "@/components/ui";

export function SelectionBar({
  count,
  busy,
  canTranscribe,
  allChosen,
  onSelectAll,
  onTranscribe,
  onDelete,
  onDone,
}: {
  count: number;
  busy: boolean;
  /** One of the chosen recordings waits for a transcript. */
  canTranscribe: boolean;
  /** Every recording shown is chosen, or none is shown. */
  allChosen: boolean;
  onSelectAll: () => void;
  onTranscribe: () => void;
  onDelete: () => void;
  onDone: () => void;
}) {
  const { t } = useI18n();
  return (
    <div
      aria-busy={busy}
      className="sticky top-2 z-10 mb-4 flex flex-wrap items-center gap-2 rounded-ctl border border-border-2 bg-surface px-3 py-2 shadow-pop"
    >
      <span aria-live="polite" className="mr-auto inline-flex items-center gap-2 text-[13px] text-body tnum">
        {busy && <Spinner size={13} />}
        {t.history.chosen(count)}
      </span>
      <Button size="sm" onClick={onSelectAll} disabled={busy || allChosen}>
        {t.history.selectAll}
      </Button>
      <Button size="sm" onClick={onTranscribe} disabled={busy || !canTranscribe}>
        {t.history.transcribeChosen}
      </Button>
      <Button size="sm" variant="destructive" onClick={onDelete} disabled={busy || count === 0}>
        {t.common.delete}
      </Button>
      <Button size="sm" variant="ghost" onClick={onDone} disabled={busy}>
        {t.history.selectDone}
      </Button>
    </div>
  );
}
