// Mic capture for in-person or solo recordings starts on home.
import { useEffect, useState } from "react";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { cancelMicRecording, stopMicRecording } from "@/lib/tauri";
import { elapsedSeconds, formatDuration } from "@/lib/types";
import { SILENCE_WARN_SEC, useRecordingLevels } from "@/lib/levels";
import { NO_PARTICIPANTS, finishParticipants } from "@/lib/participants";
import { ConfirmDialog, Toggle } from "@/components/ui";
import { LevelWave } from "@/components/composite";
import { MicIcon, StopIcon, UsersIcon } from "@/components/icons";
import { ParticipantsField } from "@/components/ParticipantsField";

// Count visible capture screens to handle pending stops.
let visibleViews = 0;

export function RecordingView() {
  const { navigate, toast, refreshRecents, mic, setMic } = useApp();
  const { t } = useI18n();
  // App tracks pending mic stops.
  const [settling, setSettling] = useState(false);
  const stopping = settling || mic?.stoppedAt != null;
  // Check screen visibility when stop completes.
  const onScreen = () => visibleViews > 0;
  useEffect(() => {
    visibleViews += 1;
    return () => {
      visibleViews -= 1;
    };
  }, []);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  // Warn about sustained mic silence (#113).
  const levels = useRecordingLevels(!!mic && !stopping);
  const silent = (levels.mic?.silentSec ?? 0) >= SILENCE_WARN_SEC;
  // Compute elapsed time from start to avoid interval drift.
  const [, forceTick] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => forceTick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, []);

  // Handle navigation after stopping.
  useEffect(() => {
    if (!mic && !stopping) navigate({ view: "home" });
  }, [mic, stopping, navigate]);
  if (!mic) return null;

  const elapsed = elapsedSeconds(mic.startedAt, mic.stoppedAt ?? Date.now());

  const stop = async () => {
    if (mic.stoppedAt != null) return;
    setSettling(true);
    setMic({ ...mic, stoppedAt: Date.now() });
    const participants = finishParticipants(mic.participants);
    try {
      const res = await stopMicRecording(mic.diarize, mic.title, mic.recordOnly, participants.names);
      if (participants.refused) toast(t.participants.notSaved(participants.refused), "error");
      setMic(null);
      refreshRecents();
      const open = () => navigate({ view: "detail", id: res.recording_id });
      if (onScreen()) open();
      else toast(t.recording.saved, "success", { label: t.job.open, onClick: open });
    } catch (e) {
      setMic(null);
      toast(translateError(e, t), "error");
      if (onScreen()) navigate({ view: "home" });
    }
  };

  const discard = async () => {
    setConfirmDiscard(false);
    if (mic.stoppedAt != null) return;
    setSettling(true);
    setMic({ ...mic, stoppedAt: Date.now() });
    try {
      await cancelMicRecording();
      toast(t.recording.discarded, "info");
    } catch (e) {
      toast(translateError(e, t), "error");
    }
    setMic(null);
    if (onScreen()) navigate({ view: "home" });
  };

  return (
    <div className="flex min-h-full flex-col items-center justify-center gap-8 px-8 py-12">
      <div className="flex items-center gap-2.5 text-[14px] text-red-light">
        <span className="h-2.5 w-2.5 animate-mjpulse rounded-full bg-live" />
        {t.recording.status}
      </div>

      <div className="font-mono text-[58px] font-medium leading-none text-ink tnum">
        {formatDuration(elapsed * 1000)}
      </div>

      <div className="flex flex-col items-center gap-2">
        <div className="flex items-center gap-3 text-green">
          <MicIcon size={18} />
          <LevelWave value={levels.mic?.meter ?? 0} label={t.recording.micLevel} />
        </div>
        {silent && (
          <p role="alert" className="max-w-[420px] text-center text-[13px] text-amber">
            {t.recording.silentWarning}
          </p>
        )}
      </div>

      <div className="flex flex-col items-center gap-[18px]">
        <button
          onClick={() => void stop()}
          disabled={stopping}
          className="inline-flex h-12 items-center gap-2.5 rounded-full border border-danger px-7 text-[14px] font-medium text-danger transition-colors hover:bg-danger-subtle disabled:opacity-60"
        >
          <StopIcon size={18} />
          {mic.recordOnly ? t.recording.stopAndSaveOnly : t.recording.stopAndSave}
        </button>
        <button
          onClick={() => setConfirmDiscard(true)}
          disabled={stopping}
          className="text-[12px] text-muted underline underline-offset-[3px] transition-colors hover:text-ink disabled:opacity-60"
        >
          {t.recording.discard}
        </button>
      </div>

      <label className="flex items-center gap-2 text-[13px] text-body">
        <Toggle
          checked={mic.recordOnly}
          onChange={(on) => setMic({ ...mic, recordOnly: on })}
          disabled={stopping}
          label={t.home.recordOnly.label}
        />
        {t.home.recordOnly.title}
      </label>

      <div className="flex w-full max-w-[420px] items-start gap-2 rounded-card border border-border-2 bg-surface px-3 py-2">
        <UsersIcon size={14} className="mt-[7px] shrink-0 text-muted" />
        <ParticipantsField
          list={mic.participants ?? NO_PARTICIPANTS}
          onChange={(participants) => setMic({ ...mic, participants })}
          placeholder={t.participants.add}
          disabled={stopping}
        />
      </div>

      <ConfirmDialog
        open={confirmDiscard}
        title={t.recording.discardConfirmTitle}
        body={t.recording.discardConfirmBody}
        confirmLabel={t.recording.discard}
        cancelLabel={t.recording.keepRecording}
        onConfirm={() => void discard()}
        onCancel={() => setConfirmDiscard(false)}
      />
    </div>
  );
}
