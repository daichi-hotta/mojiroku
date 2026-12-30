// Makes a backup and brings back what is missing from one, in the storage group of Settings (ADR-0094).
import { useState } from "react";
import { Button, ConfirmDialog, Popover, Spinner, Toggle } from "@/components/ui";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { formatModelBytes } from "@/lib/modelStorage";
import { forgetDeletions } from "@/lib/asks";
import { closeBackup, listRecordingAudio, makeBackup, openBackup, restoreBackup, stopBackup } from "@/lib/tauri";
import { recordingsRestored, runBackupWork, setFoundBackup, useBackupWork, useFoundBackup } from "./backupWork";

export function BackupRow() {
  const { t } = useI18n();
  const { toast, refreshRecents } = useApp();
  const copy = t.backup;
  const work = useBackupWork();
  const [withAudio, setWithAudio] = useState(true);
  // Null: not known.
  const [audioBytes, setAudioBytes] = useState<number | null>(null);
  const missing = useFoundBackup();

  const failed = (e: unknown) => {
    const isStop = String(e).startsWith("error.job.canceled");
    toast(isStop ? copy.stopped : translateError(e, t), isStop ? "info" : "error");
  };
  const reasons = (problems: string[]) => problems.map((p) => translateError(p, t)).join(" ");
  const notBack = (m: Parameters<typeof copy.leftOver>[0] & { problems: string[] }) =>
    copy.leftOver(m) + (m.problems.length ? copy.notAllBack(reasons(m.problems)) : "");
  const make = () =>
    runBackupWork("make", async () => {
      try {
        const made = await makeBackup(withAudio);
        if (!made) return;
        const lacks = made.problems.length ? copy.notAllIn(reasons(made.problems)) : "";
        toast(copy.made(made.name) + lacks, lacks ? "error" : "success");
      } catch (e) {
        failed(e);
      }
    });
  const choose = () =>
    runBackupWork("open", async () => {
      try {
        const found = await openBackup();
        if (found && found.recordings + found.terms + found.templates === 0) {
          const left = notBack(found);
          toast(left ? copy.noRecordingMissing + left : copy.nothingMissing, left ? "error" : "info");
        }
        else setFoundBackup(found);
      } catch (e) {
        failed(e);
      }
    });
  const restore = () => {
    const what = missing!;
    setFoundBackup(null);
    void runBackupWork("restore", async () => {
      try {
        // The terms and templates can have changed since the question.
        const words = await restoreBackup();
        forgetDeletions();
        const back = { ...words, recordings: what.recordings };
        const left = notBack(words);
        const anything = back.recordings + back.terms + back.templates > 0;
        toast((anything ? copy.restored(back) : left ? "" : copy.nothingMissing) + left, left ? "error" : anything ? "success" : "info");
        refreshRecents();
        recordingsRestored();
      } catch (e) {
        failed(e);
      }
    });
  };

  const percent = work && work.total > 0 ? Math.floor((work.done / work.total) * 100) : null;
  return (
    <>
      <div className="flex items-center gap-4 border-t border-line px-4 py-3">
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold text-ink">{copy.title}</div>
          <div className="mt-px text-[12px] text-muted">{copy.desc}</div>
        </div>
        {work ? (
          <div className="flex shrink-0 items-center gap-2 text-[12px] text-sub tnum">
            <Spinner size={13} />
            {percent === null ? copy.preparing : copy.copying(percent)}
            {work.kind !== "open" && (
              <Button size="sm" variant="secondary" onClick={() => void stopBackup()}>
                {copy.stop}
              </Button>
            )}
          </div>
        ) : (
          <div className="flex shrink-0 items-center gap-2">
            <Button size="sm" variant="secondary" onClick={() => void choose()}>
              {copy.restore}
            </Button>
            <Popover
              width={320}
              trigger={({ open, toggle }) => (
                <Button
                  size="sm"
                  variant="secondary"
                  aria-expanded={open}
                  aria-haspopup="dialog"
                  onClick={() => {
                    if (!open)
                      listRecordingAudio().then(
                        (all) => setAudioBytes(all.reduce((sum, { bytes }) => sum + bytes, 0)),
                        () => setAudioBytes(null),
                      );
                    toggle();
                  }}
                >
                  {copy.make}
                </Button>
              )}
            >
              {(close) => (
                <div role="group" aria-label={copy.make} className="p-2">
                  <div className="flex items-center justify-between gap-3 text-[13px] text-ink">
                    {copy.withAudio(audioBytes === null ? null : formatModelBytes(audioBytes))}
                    <Toggle checked={withAudio} onChange={setWithAudio} label={copy.withAudio(null)} />
                  </div>
                  <p className="mt-2 text-[12px] leading-relaxed text-muted">{copy.note}</p>
                  <div className="mt-3 flex justify-end">
                    <Button
                      size="sm"
                      onClick={() => {
                        close();
                        void make();
                      }}
                    >
                      {copy.choosePlace}
                    </Button>
                  </div>
                </div>
              )}
            </Popover>
          </div>
        )}
      </div>
      <ConfirmDialog
        open={missing !== null}
        title={missing ? copy.confirmTitle(missing) : ""}
        body={missing ? copy.confirmBody(missing) + notBack(missing) : ""}
        confirmLabel={copy.confirm}
        tone="primary"
        onConfirm={restore}
        onCancel={() => {
          setFoundBackup(null);
          void closeBackup();
        }}
      />
    </>
  );
}
