import { useEffect, useRef, useState } from "react";
import { editorKey } from "@/components/composite";
import { Button } from "@/components/ui";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { linesReplaced, replaceEdits } from "@/lib/find";
import { isDetailOpen } from "@/lib/inflightSummaries";
import { recordingChanged } from "@/lib/minutesFolder";
import { updateSegmentTexts } from "@/lib/tauri";
import type { Segment } from "@/lib/types";

/** The second row of the search: replace every place it marks (#621). The parent keeps the text. */
export function ReplaceRow({ recordingId, segments, query, value, locked, onChange, onReplaced, onClose }: {
  recordingId: string;
  segments: Segment[];
  query: string;
  value: string;
  /** Why the lines cannot be changed now. */
  locked?: string;
  onChange: (text: string) => void;
  /** The lines that were replaced, unless the row was closed meanwhile. */
  onReplaced: (edits: { before: string; after: string }[]) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const { toast } = useApp();
  const [saving, setSaving] = useState(false);
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => void (open.current = false);
  }, []);
  const edits = replaceEdits(segments, query, value);

  const save = async (changes: typeof edits, undoing: boolean) => {
    const undo = (back: typeof edits, keep = false) => ({ label: t.detail.page.undo, onClick: () => void save(back, true), keep });
    setSaving(true);
    try {
      const n = await updateSegmentTexts(recordingId, changes);
      linesReplaced(recordingId, changes);
      // An undo can come from the message after the page was left, which wrote the file.
      if (!isDetailOpen(recordingId)) recordingChanged(recordingId);
      if (!undoing && open.current) onReplaced(changes);
      const back = changes.map(({ idx, before, after }) => ({ idx, before: after, after: before }));
      if (undoing) toast(t.detail.page.undone(t.detail.page.tabs.transcript), "success");
      else toast(t.detail.find.replaced(n), "success", undo(back));
    } catch (e) {
      if (undoing && String(e).includes("error.segment.changed")) toast(t.detail.page.notUndone(t.detail.page.tabs.transcript), "info");
      // Other work runs on the recording. The same Undo works after it, however long it takes.
      else if (undoing && String(e).includes("error.segment.busy")) toast(translateError(e, t), "error", undo(changes, true));
      else toast(translateError(e, t), "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="flex w-full items-center gap-2 border-t border-line pt-1.5">
      <input
        autoFocus
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode }) !== "cancel") return;
          e.preventDefault();
          onClose();
        }}
        placeholder={t.detail.find.replaceWith}
        aria-label={t.detail.find.replaceWith}
        className="min-w-0 flex-1 bg-transparent pl-[22px] text-[13px] text-ink placeholder:text-dim"
      />
      <Button size="sm" disabled={saving || !!locked || edits.length === 0} title={locked} onClick={() => void save(edits, false)}>
        {t.detail.find.replaceAll}
      </Button>
    </div>
  );
}
