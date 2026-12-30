// The space of the audio of all recordings, in the storage group of Settings (#626).
import { useCallback, useEffect, useState } from "react";
import { Button, Popover } from "@/components/ui";
import { translateError, useI18n } from "@/i18n";
import { onRestored } from "@/features/backup/backupWork";
import { formatModelBytes } from "@/lib/modelStorage";
import { listRecordingAudio, listRecordingRows } from "@/lib/tauri";
import { formatDateShort, recordingTitle, startOf } from "@/lib/types";
import { DeleteAudioDialog, type AudioToDelete } from "./DeleteAudioDialog";

/** Enough to free most of the space; the rest follows once these are gone. */
const SHOWN = 20;

/** Reads the list each time Settings show it. No row without audio. */
export function AudioStorage({ visible }: { visible: boolean }) {
  const { t, lang } = useI18n();
  const copy = t.audioStorage;
  const [audio, setAudio] = useState<(AudioToDelete & { date: string })[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [target, setTarget] = useState<AudioToDelete | null>(null);
  const reload = useCallback(async () => {
    try {
      const [sizes, rows] = await Promise.all([listRecordingAudio(), listRecordingRows()]);
      const byId = new Map(rows.map((row) => [row.recording.id, row]));
      setAudio(
        sizes.flatMap(({ recordingId: id, bytes }) => {
          const row = byId.get(id);
          if (!row) return [];
          const { recording, segment_count } = row;
          return [{ id, bytes, name: recordingTitle(recording, lang), date: formatDateShort(startOf(recording), lang), hasTranscript: segment_count > 0 }];
        }),
      );
      setError(null);
    } catch (e) {
      setAudio([]);
      setError(e);
    }
  }, [lang]);
  useEffect(() => {
    if (visible) void reload();
  }, [visible, reload]);
  useEffect(() => onRestored(() => void reload()), [reload]);

  const total = audio.reduce((sum, { bytes }) => sum + bytes, 0);
  return (
    <>
      {error !== null && (
        <div role="alert" className="border-t border-line px-4 py-3 text-[12px] text-red-light">
          {translateError(error, t)}
        </div>
      )}
      {audio.length > 0 && (
        <div className="flex items-center gap-4 border-t border-line px-4 py-3">
          <div className="min-w-0 flex-1 text-[13px] font-semibold text-ink">{copy.total(formatModelBytes(total))}</div>
          <Popover
            width={340}
            trigger={({ open, toggle }) => (
              <Button
                size="sm"
                variant="secondary"
                aria-label={copy.tidyLabel}
                aria-expanded={open}
                aria-haspopup="dialog"
                onClick={() => {
                  if (!open) void reload();
                  toggle();
                }}
              >
                {copy.tidy}
              </Button>
            )}
          >
            {(close) => (
              <ul aria-label={copy.group} className="-m-1.5 max-h-[320px] overflow-y-auto">
                {audio.slice(0, SHOWN).map((item) => (
                  <li key={item.id} className="flex items-center gap-3 border-b border-line px-3 py-[9px] last:border-b-0">
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[13px] text-ink" title={item.name}>{item.name}</div>
                      <div className="mt-px text-[11px] text-muted">{item.date} · {formatModelBytes(item.bytes)}</div>
                    </div>
                    <button
                      type="button"
                      aria-label={copy.deleteOf(item.name)}
                      onClick={() => {
                        close();
                        setTarget(item);
                      }}
                      className="shrink-0 text-[12px] text-red-light hover:underline"
                    >
                      {copy.delete}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Popover>
        </div>
      )}
      <DeleteAudioDialog target={target} onSettled={() => void reload()} onClose={() => setTarget(null)} />
    </>
  );
}
