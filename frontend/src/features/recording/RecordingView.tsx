// マイク録音中（対面・ひとりで）。録音はホームで開始済みで、状態は App（useApp().mic）が持つ。
// ほかの画面へ移っても録音は続き、サイドバーの「録音中」からここへ戻る。停止できるのはこの画面だけ。
// 停止 → stop_mic_recording（音声確定＋ジョブ投入で即返す） → 詳細へ（進捗は DetailView が job://update で表示）。
// 「音声だけ保存」は録音中にも切り替えられる（停止時に渡すだけなので、裏側の録音には影響しない）。
import { useEffect, useState } from "react";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { cancelMicRecording, stopMicRecording } from "@/lib/tauri";
import { elapsedSeconds, formatDuration } from "@/lib/types";
import { SILENCE_WARN_SEC, useRecordingLevels } from "@/lib/levels";
import { ConfirmDialog, Toggle } from "@/components/ui";
import { LevelWave } from "@/components/composite";
import { MicIcon, StopIcon } from "@/components/icons";

// 表示中の録音画面の数。停止の確定は押した画面のインスタンスが待つが、離れて戻ると別のインスタンスが
// 表示されている。確定したときに移動するかは、押した画面ではなく、いずれかの録音画面が見えているかで決める（#244）。
let visibleViews = 0;

export function RecordingView() {
  const { navigate, toast, refreshRecents, mic, setMic } = useApp();
  const { t } = useI18n();
  // 停止の確定待ちは App の mic.stoppedAt が持つ（画面を離れて戻っても、もう一度押せないように）。
  // 手元の stopping は、確定して mic が空になったあと、ホームへ戻す処理が先に走らないためだけに使う。
  const [settling, setSettling] = useState(false);
  const stopping = settling || mic?.stoppedAt != null;
  // 確定したときに、録音画面にいるかどうか（離れていたら、移動せずトーストで知らせる）。
  const onScreen = () => visibleViews > 0;
  useEffect(() => {
    visibleViews += 1;
    return () => {
      visibleViews -= 1;
    };
  }, []);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  // 実際のマイク入力（#113）。無音が続いたら、停止してから気づく前に知らせる。
  const levels = useRecordingLevels(!!mic && !stopping);
  const silent = (levels.mic?.silentSec ?? 0) >= SILENCE_WARN_SEC;
  // 経過時間は開始時刻からの差分で出す。setInterval は再描画のトリガにだけ使う（Issue #6）。
  const [, forceTick] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => forceTick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, []);

  // 録音していないのにこの画面に来たとき（停止直後など）はホームへ。
  useEffect(() => {
    if (!mic && !stopping) navigate({ view: "home" });
  }, [mic, stopping, navigate]);
  if (!mic) return null;

  const elapsed = elapsedSeconds(mic.startedAt, mic.stoppedAt ?? Date.now());

  const stop = async () => {
    if (mic.stoppedAt != null) return;
    setSettling(true);
    setMic({ ...mic, stoppedAt: Date.now() });
    try {
      const res = await stopMicRecording(mic.diarize, mic.title, mic.recordOnly);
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
        <span className="h-2.5 w-2.5 animate-mjpulse rounded-full bg-red" />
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
          className="inline-flex h-12 items-center gap-2.5 rounded-full bg-danger px-7 text-[14px] font-medium text-white ring-4 ring-red/20 transition-colors hover:bg-red-light disabled:opacity-60"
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
