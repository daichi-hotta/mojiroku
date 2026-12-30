// Says which lines are chosen for removal and asks before they go (ADR-0095).
import { useEffect, useState } from "react";
import { Button, ConfirmDialog } from "@/components/ui";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { forgetAnswers } from "@/lib/asks";
import { recordingChanged } from "@/lib/minutesFolder";
import { removePassage } from "@/lib/tauri";
import { formatTimestamp } from "@/lib/types";
import { passageSettled, passageStarted, type Passage } from "./passage";

export function PassageBar({ recordingId, passage, complete, hasAudio, hasMinutes, captionsGo, locked, onClose }: {
  recordingId: string;
  /** Null until a line is chosen. */
  passage: Passage | null;
  /** Both ends were clicked. */
  complete: boolean;
  hasAudio: boolean;
  hasMinutes: boolean;
  /** Live captions and translations that do not say when they were spoken go wherever the passage is. */
  captionsGo?: "all" | "some";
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
      // Escape in a field, or with a menu or a dialog open, is about that one.
      const elsewhere = (e.target as HTMLElement | null)?.closest?.("input, textarea, select, [contenteditable=true]") ?? document.querySelector("[role=dialog], [role=menu], [data-popover]");
      if (e.key === "Escape" && !elsewhere && !e.isComposing && e.keyCode !== 229) onClose();
    };
    // Before the menu hears it and closes.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [asking, onClose]);

  const remove = async () => {
    if (!passage || busy) return;
    setBusy(true);
    passageStarted(recordingId);
    let removed: Passage | null = null;
    try {
      await removePassage(recordingId, passage.startMs, passage.endMs, passage.lines.length);
      removed = passage;
      toast(copy.removed(passage.lines.length, hasAudio), "success");
      // At once, also with the page open: the file in the folder has these lines too.
      recordingChanged(recordingId);
      forgetAnswers(recordingId);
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
  const range = passage ? copy.range(formatTimestamp(passage.startMs), passage.endMs === null ? null : formatTimestamp(passage.endMs)) : "";
  return (
    <div
      role="group"
      aria-label={copy.start}
      className="sticky top-12 z-10 -mx-1 mb-2 flex flex-wrap items-center gap-2 rounded-ctl border border-border-2 bg-surface px-3 py-2 shadow-pop"
    >
      <div className="min-w-0 flex-1 text-[12px] text-sub" aria-live="polite">
        {passage ? (
          <>
            <span className="font-semibold text-ink tnum">{copy.chosen(range, passage.lines.length)}</span> {complete ? copy.chooseAnew : copy.chooseLast}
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
        title={copy.confirmTitle(passage?.lines.length ?? 0, hasAudio)}
        body={copy.confirmBody({ range, hasAudio, hasMinutes, captionsGo })}
        confirmLabel={copy.remove}
        busy={busy}
        onConfirm={() => void remove()}
        onCancel={() => setAsking(false)}
      />
    </div>
  );
}
