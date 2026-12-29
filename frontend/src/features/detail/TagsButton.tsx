// The tags of a recording in the details header. The history can be filtered by them.
import { useEffect, useState } from "react";
import { useApp } from "@/lib/app";
import { changedOnPage } from "@/lib/minutesFolder";
import { translateError, useI18n } from "@/i18n";
import { getTags, listTags, setTags } from "@/lib/tauri";
import { TagPicker } from "@/components/TagPicker";
import { Popover } from "@/components/ui";
import { TagIcon } from "@/components/icons";

export function TagsButton({ recordingId }: { recordingId: string }) {
  const { toast } = useApp();
  const { t } = useI18n();
  // Null until read. Tags that cannot be read hide the button, so that no save replaces them.
  const [tags, setShown] = useState<string[] | null>(null);
  const [known, setKnown] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let current = true;
    getTags(recordingId)
      .then((now) => current && setShown(now))
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, [recordingId]);

  if (!tags) return null;

  const save = async (next: string[]) => {
    if (busy) return false;
    setBusy(true);
    try {
      setShown(await setTags(recordingId, next));
      changedOnPage(recordingId);
      return true;
    } catch (e) {
      toast(translateError(e, t), "error");
      return false;
    } finally {
      setBusy(false);
    }
  };

  return (
    <Popover
      align="left"
      width={320}
      trigger={({ open, toggle }) => (
        <button
          type="button"
          onClick={() => {
            if (!open) listTags().then(setKnown, () => setKnown([]));
            toggle();
          }}
          aria-expanded={open}
          aria-label={tags.length ? t.tags.button(tags.join(", ")) : undefined}
          className="inline-flex h-6 max-w-[280px] items-center gap-1 rounded-md border border-border-3 px-2 text-[11px] text-sub transition-colors hover:bg-hover hover:text-ink"
        >
          <TagIcon size={11} className="shrink-0" />
          <span className="truncate">{tags.length ? tags.join(", ") : t.tags.add}</span>
        </button>
      )}
    >
      <TagPicker
        tags={tags}
        known={known}
        busy={busy}
        onToggle={(tag, on) => void save(on ? [...tags, tag] : tags.filter((x) => x !== tag))}
        onAdd={(tag) => save([...tags, tag])}
      />
    </Popover>
  );
}
