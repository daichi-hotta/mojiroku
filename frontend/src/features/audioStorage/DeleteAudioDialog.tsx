// Asks before only the audio of a recording is deleted, in Settings and in the recording (#626).
import { useState } from "react";
import { ConfirmDialog } from "@/components/ui";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { formatModelBytes } from "@/lib/modelStorage";
import { deleteRecordingAudio } from "@/lib/tauri";

export interface AudioToDelete {
  id: string;
  name: string;
  bytes: number;
  /** Without a transcript nothing is left to read. */
  hasTranscript: boolean;
}

export function DeleteAudioDialog({ target, onSettled, onClose }: {
  target: AudioToDelete | null;
  /** Also after an error, because a part of the files can be gone then. */
  onSettled: () => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const { toast } = useApp();
  const [busy, setBusy] = useState(false);
  const copy = t.audioStorage;

  const remove = async () => {
    if (!target || busy) return;
    setBusy(true);
    try {
      const freed = await deleteRecordingAudio(target.id);
      toast(copy.deleted(formatModelBytes(freed)), "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setBusy(false);
      onClose();
      onSettled();
    }
  };

  const size = target ? formatModelBytes(target.bytes) : "";
  return (
    <ConfirmDialog
      open={target !== null}
      title={copy.confirmTitle}
      body={target ? (target.hasTranscript ? copy.confirmBody : copy.confirmBodyNoText)(target.name, size) : undefined}
      confirmLabel={copy.delete}
      busy={busy}
      onConfirm={() => void remove()}
      onCancel={onClose}
    />
  );
}
