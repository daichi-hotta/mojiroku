// Says which lines are chosen for removal and asks before they go (ADR-0095).
import { useEffect, useState } from "react";
import { Button, ConfirmDialog } from "@/components/ui";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { recordingChanged } from "@/lib/minutesFolder";
import { removePassage } from "@/lib/tauri";
import { formatTimestamp } from "@/lib/types";
import { passageSettled, type Passage } from "./passage";

export function PassageBar({ recordingId, passage, hasMinutes, locked, onClose }: {
  recordingId: string;
  /** Null until a line is chosen. */
  passage: Passage | null;
  hasMinutes: boolean;
  /** Why nothing can be removed now. */
  locked?: string;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const { toast } = useApp();
  const copy = t.passage;
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (asking) return;
    const onKey = (e: KeyboardEvent) => {
      // Escape in a field, a menu or a dialog is about that one.
      const elsewhere = (e.target as HTMLElement | null)?.closest?.("input, textarea, select, [contenteditable=true], [role=dialog], [role=menu]");
      if (e.key === "Escape" && !e.defaultPrevented && !elsewhere && !e.isComposing && e.keyCode !== 229) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [asking, onClose]);

  const remove = async () => {
    if (!passage || busy) return;
    setBusy(true);
    let removed: Passage | null = null;
    try {
      await removePassage(recordingId, passage.startMs, passage.endMs, passage.lines.length);
      removed = passage;
      toast(copy.removed(passage.lines.length), "success");
      // At once, also with the page open: the file in the folder has these lines too.
      recordingChanged(recordingId);
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setBusy(false);
      setAsking(false);
      // Also after an error, because the sound can be gone then.
      passageSettled(recordingId, removed);
    }
  };

  // What becomes silent, which can be more than the lines.
  const range = passage ? `${formatTimestamp(passage.startMs)} – ${formatTimestamp(passage.shownEndMs)}` : "";
  return (
    <div
      role="group"
      aria-label={copy.start}
      className="sticky top-12 z-30 -mx-1 mb-2 flex flex-wrap items-center gap-2 rounded-ctl border border-border-2 bg-surface px-3 py-2 shadow-pop"
    >
      <div className="min-w-0 flex-1 text-[12px] text-sub" aria-live="polite">
        {passage ? (
          <>
            <span className="font-semibold text-ink tnum">{copy.chosen(range, passage.lines.length)}</span> {copy.chooseLast}
          </>
        ) : (
          copy.chooseFirst
        )}
      </div>
      <Button size="sm" variant="secondary" onClick={onClose}>
        {t.common.cancel}
      </Button>
      <Button size="sm" variant="danger" disabled={!passage || !!locked} title={locked} onClick={() => setAsking(true)}>
        {copy.remove}
      </Button>
      <ConfirmDialog
        open={asking && !!passage}
        title={copy.confirmTitle(passage?.lines.length ?? 0)}
        body={copy.confirmBody(range, hasMinutes)}
        confirmLabel={copy.remove}
        busy={busy}
        onConfirm={() => void remove()}
        onCancel={() => setAsking(false)}
      />
    </div>
  );
}
