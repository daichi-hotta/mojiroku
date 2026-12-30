// Actions for the recordings chosen in the history (#637). It stays visible while the list scrolls.
import { useI18n } from "@/i18n";
import { TagPicker } from "@/components/TagPicker";
import { Button, Popover, Spinner } from "@/components/ui";

export function SelectionBar({
  count,
  busy,
  canTranscribe,
  canAsk,
  canSave,
  allChosen,
  tags,
  partlyTags,
  knownTags,
  onSelectAll,
  onTranscribe,
  onAsk,
  onSave,
  onTag,
  onTagsOpen,
  onDelete,
  onDone,
}: {
  count: number;
  busy: boolean;
  /** One of the chosen recordings waits for a transcript. */
  canTranscribe: boolean;
  /** One of them has minutes. */
  canAsk: boolean;
  /** One of them has minutes for the folder. Null: no folder is chosen in the settings. */
  canSave: boolean | null;
  /** Every recording shown is chosen, or none is shown. */
  allChosen: boolean;
  /** Tags that every chosen recording has. */
  tags: string[];
  /** Tags that only some of them have. */
  partlyTags: string[];
  /** Every tag in use. */
  knownTags: string[];
  onSelectAll: () => void;
  onTranscribe: () => void;
  onAsk: () => void;
  onSave: () => void;
  /** Puts a tag on all of them or takes it off. Whether it worked for each. */
  onTag: (tag: string, on: boolean) => Promise<boolean>;
  onTagsOpen: (open: boolean) => void;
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
      <Button size="sm" onClick={onAsk} disabled={busy || !canAsk}>
        {t.history.ask.open}
      </Button>
      <Popover
        width={320}
        onOpenChange={onTagsOpen}
        trigger={({ open, toggle }) => (
          <Button size="sm" onClick={toggle} aria-expanded={open} disabled={!open && (busy || count === 0)}>
            {t.tags.label}
          </Button>
        )}
      >
        <TagPicker
          tags={tags}
          partly={partlyTags}
          known={knownTags}
          busy={busy || count === 0}
          onToggle={(tag, on) => void onTag(tag, on)}
          onAdd={(tag) => onTag(tag, true)}
        />
      </Popover>
      {canSave !== null && (
        <Button size="sm" onClick={onSave} disabled={busy || !canSave}>
          {t.history.saveChosen}
        </Button>
      )}
      <Button size="sm" variant="destructive" onClick={onDelete} disabled={busy || count === 0}>
        {t.common.delete}
      </Button>
      <Button size="sm" variant="ghost" onClick={onDone} disabled={busy}>
        {t.history.selectDone}
      </Button>
    </div>
  );
}
