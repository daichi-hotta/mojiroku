// Says which lines are chosen for removal and asks before they go (ADR-0095).
import { useEffect, useState } from "react";
import { Button, ConfirmDialog } from "@/components/ui";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { recordingChanged } from "@/lib/minutesFolder";
import { removePassage } from "@/lib/tauri";
import { formatTimestamp } from "@/lib/types";
import type { Passage } from "./passage";

export function PassageBar({ recordingId, passage, hasMinutes, locked, onSettled, onClose }: {
  recordingId: string;
  /** Null until a line is chosen. */
  passage: Passage | null;
  hasMinutes: boolean;
  /** Why nothing can be removed now. */
  locked?: string;
  /** Also after an error, because the sound can be gone then. */
  onSettled: () => void;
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
      if (e.key === "Escape" && !e.isComposing && e.keyCode !== 229) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [asking, onClose]);

  const remove = async () => {
    if (!passage || busy) return;
    setBusy(true);
    try {
      await removePassage(recordingId, passage.startMs, passage.endMs, passage.lines.length);
      toast(copy.removed(passage.lines.length), "success");
      // At once, also with the page open: the file in the folder has these lines too.
      recordingChanged(recordingId);
      onClose();
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setBusy(false);
      setAsking(false);
      onSettled();
    }
  };

  const first = passage?.lines[0];
  const range = passage && first
    ? `${formatTimestamp(first.start_ms)} – ${formatTimestamp(Math.max(...passage.lines.map((l) => l.end_ms)))}`
    : "";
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
