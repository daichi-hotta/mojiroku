// 会議モード（Studio 08）— システム音声＋マイクをローカルキャプチャ + ライブノート。
// 録音状態はアプリ全体（App.tsx / useApp().meeting）が持つので、画面遷移しても継続する。
// この画面は「開始（idle）」と「録音中（capturing/stopping）」の2モードを描画するだけ。
// ライブ AI ノートは未実装（停止後に詳細画面で生成）。モック表示は撤去済み。
import { useEffect, useRef, useState } from "react";
import { useApp } from "@/lib/app";
import {
  checkSystemAudioPermission,
} from "@/lib/tauri";
import { cx } from "@/lib/cx";
import { useI18n } from "@/i18n";
import { elapsedSeconds, formatTimestamp } from "@/lib/types";
import { Button, ConfirmDialog, Popover } from "@/components/ui";
import { LevelMeter, PrivacyBar } from "@/components/composite";
import { useRecordingLevels } from "@/lib/levels";
import { getTranslationPanelOpen, setTranslationPanelOpen } from "@/lib/prefs";
import { CheckIcon, ShieldIcon, StopIcon, VideoIcon } from "@/components/icons";

import { LiveTranslationPanel } from "./LiveTranslationPanel";
import { ModelSetupCard, useLiveModels } from "@/features/setup/ModelSetup";

// 両方のトラックがこの秒数以上無音なら「音を拾えていない」と知らせる。会議は沈黙もあるので長め。
const MEETING_SILENCE_WARN_SEC = 20;

// 開始時にライブ文字起こしのモデルが無かった会議（開始時刻）。
const unavailableMeetings = new Set<number>();

export function MeetingView() {
  const { meeting, startMeeting, stopMeeting, setMeetingRecordOnly, discardMeeting, liveSnapshot, translation, translationTarget, setTranslationTarget } = useApp();
  const { t } = useI18n();
  const capturing = meeting.status === "capturing";
  const stopping = meeting.status === "stopping";
  const recordOnly = meeting.recordOnly ?? false;

  // 開始画面（idle）の許可プリフライト。録音は開始しない（押した瞬間に録らないのが要件）。
  const [denied, setDenied] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  // 翻訳パネルを閉じると文字起こしが全幅になる。翻訳の状態は App が持つので閉じても続く（#196）。
  const [translationOpen, setTranslationOpen] = useState(getTranslationPanelOpen);
  const toggleTranslation = () => {
    setTranslationOpen((open) => {
      setTranslationPanelOpen(!open);
      return !open;
    });
  };

  // ライブ文字起こし（増分C）。確定行＋未確定 tail の現在ビュー全体が毎 tick 届く。使い捨て。
  // 画面に戻った直後は空だが、次の tick で現在ビュー一式が再配信されるので自然に復元する。
  // App now retains this snapshot across navigation; no next-tick wait is needed.
  const liveLines = liveSnapshot?.lines ?? [];
  const liveModels = useLiveModels();
  // この会議が始まった時点でモデルが無かったか。live_stt は開始時にモデルが無いと終わり、
  // 途中で取得しても始まらないので、取得後も「この会議では出ない」と言い続ける（#112 レビュー）。
  // 画面を離れて戻っても保つため、会議の開始時刻をキーにモジュールで覚える。
  const startedAt = meeting.startedAt;
  if (capturing && startedAt !== null && liveModels.ready === false) unavailableMeetings.add(startedAt);
  const liveUnavailable = capturing && startedAt !== null && unavailableMeetings.has(startedAt);
  const levels = useRecordingLevels(capturing);
  const meetingSilent =
    capturing &&
    (levels.mic?.silentSec ?? 0) >= MEETING_SILENCE_WARN_SEC &&
    (levels.system?.silentSec ?? 0) >= MEETING_SILENCE_WARN_SEC;
  const liveScrollRef = useRef<HTMLDivElement | null>(null);

  // idle のときだけ許可状態を確認して開始ボタン/誘導の出し分けに使う。
  useEffect(() => {
    if (meeting.status !== "idle") return;
    let active = true;
    checkSystemAudioPermission()
      .then((g) => {
        if (active) setDenied(!g);
      })
      .catch(() => {
        if (active) setDenied(false);
      });
    return () => {
      active = false;
    };
  }, [meeting.status]);

  // 経過時間は startedAt から算出（遷移して戻っても連続）。1 秒ごとに再描画。
  const [, forceTick] = useState(0);
  useEffect(() => {
    if (meeting.status === "idle") return;
    const t = window.setInterval(() => forceTick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [meeting.status]);
  const elapsed = elapsedSeconds(meeting.startedAt, Date.now());

  // 新しい行が来たら最下部へ自動スクロール。
  useEffect(() => {
    const el = liveScrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [liveLines]);

  const begin = async () => {
    const r = await startMeeting();
    if (r === "denied") setDenied(true);
    // started → status=capturing で自動的に録音中ビューへ切替（遷移は不要）。
  };

  // ── 開始画面（idle）。サイドバー/ホームから来た直後はここ。録音はボタンで開始。 ──
  if (meeting.status === "idle") {
    return (
      <div className="flex min-h-full flex-col items-center justify-center px-8 py-12">
        <div className="w-full max-w-[460px] rounded-win border border-border bg-surface p-8 text-center">
          <span className="mx-auto flex h-14 w-14 items-center justify-center rounded-win bg-brand/15 text-brand-light">
            <VideoIcon size={26} />
          </span>
          <h1 className="mt-4 text-[18px] font-bold text-ink">{t.meeting.idle.title}</h1>
          <p className="mt-2 text-[13px] leading-relaxed text-muted">{t.meeting.idle.desc}</p>

          {denied ? (
            <div className="mt-6 rounded-card border border-amber/30 bg-amber/10 px-4 py-3.5 text-left">
              <div className="flex items-center gap-2 text-[13px] font-medium text-amber">
                <ShieldIcon size={15} />
                {t.meeting.idle.permTitle}
              </div>
              <p className="mt-1.5 text-[12px] leading-relaxed text-muted">
                {t.meeting.idle.permBody}
              </p>
              <button
                onClick={begin}
                className="mt-3 inline-flex h-9 items-center gap-2 rounded-btn border border-border-2 bg-surface-2 px-4 text-[13px] font-medium text-ink transition-colors hover:bg-hover"
              >
                {t.meeting.idle.permStart}
              </button>
            </div>
          ) : (
            <button
              onClick={begin}
              className="bg-brand-gradient mt-6 inline-flex h-12 w-full items-center justify-center gap-2.5 rounded-btn text-[14px] font-medium text-white transition-[filter] hover:brightness-110"
            >
              <span className="h-2.5 w-2.5 rounded-full bg-white/90" />
              {t.meeting.idle.start}
            </button>
          )}

          <ModelSetupCard variant="meeting" className="mt-5 text-left" />
          <div className="mt-5">
            <PrivacyBar>{t.meeting.idle.privacy}</PrivacyBar>
          </div>
          <p className="mt-3 text-[11px] leading-relaxed text-faint">
            {t.meeting.idle.headphoneHint}
          </p>
        </div>
      </div>
    );
  }

  // ── 録音中（capturing / stopping） ──
  return (
    <div className="flex h-full min-h-full flex-col bg-bg">
      {/* ヘッダ */}
      <header className="flex items-center justify-between gap-4 border-b border-line px-6 py-3.5">
        <div className="flex min-w-0 items-center gap-3">
          <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-ctl bg-brand/15 text-brand-light">
            <VideoIcon size={18} />
          </span>
          <div className="min-w-0">
            <h1 className="truncate text-[15px] font-bold text-ink">{t.meeting.live.title}</h1>
            <div className="mt-0.5 truncate text-[11px] text-muted">
              {recordOnly ? t.meeting.live.subtitleRecordOnly : t.meeting.live.subtitle}
            </div>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-3.5">
          {/* システム音声 + マイク レベルメータ */}
          <div className="flex items-center gap-2 rounded-btn border border-border-2 bg-surface-2 px-3 py-1.5">
            <span className="text-[12px] text-body">
              {capturing ? t.meeting.live.meterCapturing : t.app.meetingBar.saving}
            </span>
            {/* 実際の入力音量（#113）。上=マイク（自分）、下=システム音声（相手）。 */}
            <span className="flex w-16 flex-col gap-[3px]">
              <LevelMeter value={levels.mic?.meter ?? 0} segments={12} height={4} label={t.meeting.live.micLevel} />
              <LevelMeter value={levels.system?.meter ?? 0} segments={12} height={4} label={t.meeting.live.systemLevel} />
            </span>
          </div>

          {/* 録音タイマー */}
          <div className="flex items-center gap-2">
            <span className="h-2 w-2 animate-mjpulse rounded-full bg-red ring-[3px] ring-red/20" />
            <span className="font-mono text-[13px] text-ink tnum">
              {formatTimestamp(elapsed * 1000)}
            </span>
          </div>

          {/* … メニュー: 「音声だけ保存」（#224）。オンなら停止時に文字起こしを積まない。 */}
          <Popover
            width={280}
            trigger={({ open, toggle }) => (
              <button
                onClick={toggle}
                disabled={stopping}
                aria-label={t.meeting.live.more}
                aria-haspopup="menu"
                aria-expanded={open}
                className="inline-flex h-8 w-8 items-center justify-center rounded-ctl border border-border-2 bg-surface-2 text-[14px] text-body transition-colors hover:bg-hover disabled:cursor-not-allowed disabled:opacity-45"
              >
                …
              </button>
            )}
          >
            <div role="menu">
              <button
                role="menuitemcheckbox"
                aria-checked={recordOnly}
                onClick={() => setMeetingRecordOnly(!recordOnly)}
                className="flex w-full items-start gap-2.5 rounded-ctl px-2.5 py-2 text-left transition-colors hover:bg-popover-2"
              >
                <span className="mt-0.5 w-3.5 shrink-0 text-brand-light">
                  {recordOnly && <CheckIcon size={14} />}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block text-[13px] text-body">{t.meeting.live.recordOnly}</span>
                  <span className="mt-0.5 block text-[11px] leading-relaxed text-muted">
                    {t.meeting.live.recordOnlyHint}
                  </span>
                </span>
              </button>
            </div>
          </Popover>

          {/* 破棄（保存しない） */}
          <Button
            variant="secondary"
            size="sm"
            onClick={() => setConfirmDiscard(true)}
            disabled={stopping}
          >
            {t.meeting.live.discard}
          </Button>

          <Button
            variant="destructive"
            size="sm"
            icon={<StopIcon size={14} />}
            onClick={() => void stopMeeting()}
            disabled={stopping}
          >
            {stopping
              ? t.app.meetingBar.saving
              : recordOnly
                ? t.meeting.live.stopAndSaveOnly
                : t.app.meetingBar.stopAndSave}
          </Button>
        </div>
      </header>

      {/* プライバシーバー */}
      <div className="px-6 py-2">
        <PrivacyBar>{t.meeting.live.privacy}</PrivacyBar>
        {meetingSilent && (
          <p role="alert" className="mt-2 rounded-ctl border border-amber/30 bg-amber/10 px-3 py-2 text-[12px] text-amber">
            {t.meeting.live.silentWarning}
          </p>
        )}
      </div>

      {/* 2 カラム */}
      <div className="flex min-h-0 flex-1">
        {/* 左: ライブ文字起こし */}
        <section className="flex min-w-0 flex-[1.35] flex-col border-r border-line">
          <div className="flex items-center px-5 pb-2.5 pt-3.5">
            <span className="text-[12px] font-bold tracking-wide text-sub">
              {t.meeting.live.transcriptLabel}
            </span>
          </div>

          <div className="min-h-0 flex-1 overflow-auto px-5 pb-5 pt-1">
            {liveLines.length > 0 ? (
              // 実キャプチャ中: ライブ文字起こし（増分C）。確定行＋未確定 tail を流す。これは
              // 使い捨てプレビューで、保存時に話者分離つきデュアルトラックで作り直す（権威）。
              <div className="flex h-full flex-col">
                <div ref={liveScrollRef} className="min-h-0 flex-1 overflow-auto pr-1">
                  {liveLines.map((l, i) => (
                    <div key={l.id} className="py-1">
                      <span
                        className={cx(
                          "text-[14px] leading-[1.7]",
                          l.committed ? "text-speech" : "text-muted",
                        )}
                      >
                        {l.text}
                      </span>
                      {!l.committed && i === liveLines.length - 1 && (
                        <span className="ml-1 inline-block h-3.5 w-0.5 animate-mjpulse bg-brand align-middle" />
                      )}
                    </div>
                  ))}
                </div>
                <div className="shrink-0 border-t border-line px-1 pt-2 text-[11px] leading-relaxed text-faint">
                  {recordOnly ? t.meeting.live.draftFooterRecordOnly : t.meeting.live.draftFooter}
                </div>
              </div>
            ) : (
              // モデルが無いとライブ文字起こしは出ない（#112）。待たせずにそう言う。
              liveUnavailable ? (
                <div className="flex min-h-0 flex-1 items-center justify-center px-2">
                  {liveModels.ready === false ? (
                    <ModelSetupCard variant="live" className="w-full max-w-[460px]" />
                  ) : (
                    <p className="max-w-[420px] text-center text-[13px] leading-relaxed text-muted">
                      {t.setup.readyNextMeeting}
                    </p>
                  )}
                </div>
              ) : (
              // ウォームアップ（モデルロード中 / まだ発話なし）。
              <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-6 text-center">
                <span className="h-2 w-2 animate-mjpulse rounded-full bg-red" />
                <span className="text-[13px] text-body">{t.meeting.live.warmupTitle}</span>
                <span className="text-[12px] text-muted">{t.meeting.live.warmupHint}</span>
              </div>
              )
            )}
          </div>
        </section>

        <LiveTranslationPanel translation={translation} target={translationTarget}
          setTarget={setTranslationTarget} capturing={capturing}
          open={translationOpen} onToggle={toggleTranslation} />
      </div>

      <ConfirmDialog
        open={confirmDiscard}
        title={t.meeting.discardConfirm.title}
        body={t.meeting.discardConfirm.body}
        confirmLabel={t.meeting.discardConfirm.confirm}
        onConfirm={() => {
          setConfirmDiscard(false);
          void discardMeeting();
        }}
        onCancel={() => setConfirmDiscard(false)}
      />
    </div>
  );
}
