// オンライン会議の記録（2026-12 の UI 見直し）。録音はホームの「オンライン会議」で始め、状態は
// アプリ全体（App.tsx / useApp().meeting）が持つので、画面を移っても続く。
// この画面が描くのは 2 つ。録音していないとき（idle）はシステム音声の許可の案内、録音中はライブ文字起こし。
// 停止できるのはこの画面の「停止して保存」だけ。翻訳・「音声だけ保存」・「保存せずに終了」は「…」メニューに入れた。
import { useCallback, useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { relaunch } from "@tauri-apps/plugin-process";
import { useApp } from "@/lib/app";
import { checkSystemAudioPermission, getMeetingLanguage, liveTranslationSupported, setMeetingLanguage } from "@/lib/tauri";
import { cx } from "@/lib/cx";
import { translateError, useI18n } from "@/i18n";
import { elapsedSeconds, formatTimestamp } from "@/lib/types";
import { Button, ConfirmDialog, MoreMenu, Spinner } from "@/components/ui";
import { LevelWave } from "@/components/composite";
import { useRecordingLevels } from "@/lib/levels";
import { TRANSLATION_MODEL_FILE, startModelDownload, useModelDownloads } from "@/lib/modelDownloads";
import { getTranslationPanelOpen, setTranslationPanelOpen } from "@/lib/prefs";
import {
  FileAudioIcon,
  MicIcon,
  ShieldIcon,
  SpeakerIcon,
  StopIcon,
  TranslateIcon,
  TrashIcon,
  VideoIcon,
  XIcon,
} from "@/components/icons";

import { LiveTranslationPanel } from "./LiveTranslationPanel";
import { ModelSetupCard, useLiveModels } from "@/features/setup/ModelSetup";

// 両方のトラックがこの秒数以上無音なら「音を拾えていない」と知らせる。会議は沈黙もあるので長め。
const MEETING_SILENCE_WARN_SEC = 20;

// システム設定の「画面とシステムオーディオの収録」を直接開く。
const SCREEN_CAPTURE_SETTINGS = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

// 開始時にライブ文字起こしのモデルが無かった会議（開始時刻）。
const unavailableMeetings = new Set<number>();

export function MeetingView() {
  const {
    meeting,
    stopMeeting,
    setMeetingRecordOnly,
    discardMeeting,
    liveSnapshot,
    translation,
    translationTarget,
    setTranslationTarget,
    meetingLanguage,
    applyMeetingLanguage,
    navigate,
    toast,
  } = useApp();
  const { t } = useI18n();
  const capturing = meeting.status === "capturing";
  const stopping = meeting.status === "stopping";
  // 「音声だけ保存」（#224）。オンなら停止時に文字起こしを積まず、両トラックだけ保存する。
  const recordOnly = meeting.recordOnly ?? false;
  const [confirmDiscard, setConfirmDiscard] = useState(false);

  // 翻訳パネルを隠すと文字起こしが全幅になる。翻訳の状態は App が持つので隠しても続く（#196）。
  const [translationOpen, setTranslationOpen] = useState(getTranslationPanelOpen);
  const showTranslation = (open: boolean) => {
    setTranslationOpen(open);
    setTranslationPanelOpen(open);
  };
  const { downloads } = useModelDownloads();
  const translationModel = downloads[TRANSLATION_MODEL_FILE];
  const translationModelReady = translationModel?.status === "ready";
  // パネルを開いている間に翻訳を始めるか。開いたときに立て、「翻訳を止める」で下ろす。
  // モデルを「取得」した直後にも始まるよう、パネルを開いたままの間は覚えておく。
  // 前の会議で開いたまま終わったパネル（設定で覚えている）も、開いた時点で始める。
  const [wantTranslation, setWantTranslation] = useState(getTranslationPanelOpen);
  // この Mac のメモリで翻訳が使えるか。使えなければモデルの取得を勧めない。
  // null = 確かめ中。確かめられなかったときは使えない扱い（Rust もメモリ量が分からなければ断る）。
  const [translationSupported, setTranslationSupported] = useState<boolean | null>(null);
  useEffect(() => {
    let active = true;
    liveTranslationSupported()
      .then((ok) => active && setTranslationSupported(ok))
      .catch(() => active && setTranslationSupported(false));
    return () => {
      active = false;
    };
  }, []);
  // A language saved in Settings during the meeting also changes the running meeting (Rust does it),
  // so ask for it once when the screen opens (#357). null = no meeting runs.
  // An answer that arrives after the user pressed the switch is ignored.
  const switchPressed = useRef(false);
  useEffect(() => {
    let active = true;
    getMeetingLanguage()
      .then((language) => active && !switchPressed.current && language && applyMeetingLanguage(language))
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [applyMeetingLanguage]);
  const [changingLanguage, setChangingLanguage] = useState(false);
  const changeLanguage = async (language: "ja" | "en") => {
    if (changingLanguage || language === meetingLanguage) return;
    switchPressed.current = true;
    setChangingLanguage(true);
    try {
      await setMeetingLanguage(language);
      applyMeetingLanguage(language);
      toast(t.meeting.live.languageChanged(language), "info");
    } catch (e) {
      const message = translateError(e, t);
      toast(message === String(e) ? t.meeting.live.languageFailed : message, "error");
    } finally {
      setChangingLanguage(false);
    }
  };
  // 止めて保存が断られて記録に戻ったときの翻訳の再開は App が受け持つ（この画面を出していなくても戻る）。
  // 確認を出している間に保存が始まったら（3 時間の自動停止など）確認は取り下げる。
  // 保存が断られて記録に戻っても、確認がひとりでに出直さないようにする。
  useEffect(() => {
    if (!capturing) setConfirmDiscard(false);
  }, [capturing]);
  useEffect(() => {
    if (!wantTranslation || !translationOpen || !capturing || !translationModelReady) return;
    if (translation.enabled || translation.starting || translation.unavailable || translation.historyFull) return;
    translation.start(translationTarget);
    setWantTranslation(false);
  }, [wantTranslation, translationOpen, capturing, translationModelReady, translation, translationTarget]);

  // ライブ文字起こし（増分C）。確定行＋未確定 tail の現在ビュー全体が毎 tick 届く。App が画面遷移をまたいで持つ。
  const liveLines = liveSnapshot?.lines ?? [];
  const liveModels = useLiveModels();
  // この会議が始まった時点でモデルが無かったか。live_stt は開始時にモデルが無いと終わり、
  // 途中で取得しても始まらないので、取得後も「この会議では出ない」と言い続ける（#112 レビュー）。
  // 画面を離れて戻っても保つため、会議の開始時刻をキーにモジュールで覚える。
  const startedAt = meeting.startedAt;
  if (capturing && startedAt !== null && liveModels.ready === false) unavailableMeetings.add(startedAt);
  const liveUnavailable = capturing && startedAt !== null && unavailableMeetings.has(startedAt);
  const levels = useRecordingLevels(capturing);
  // マイクを録らない会議（#349）は、システム音声だけで無音を判断する。
  const withoutMic = meeting.withoutMic ?? false;
  const meetingSilent =
    capturing &&
    (withoutMic || (levels.mic?.silentSec ?? 0) >= MEETING_SILENCE_WARN_SEC) &&
    (levels.system?.silentSec ?? 0) >= MEETING_SILENCE_WARN_SEC;
  const liveScrollRef = useRef<HTMLDivElement | null>(null);

  // 経過時間は startedAt から算出（遷移して戻っても連続）。1 秒ごとに再描画。
  const [, forceTick] = useState(0);
  useEffect(() => {
    if (meeting.status === "idle") return;
    const id = window.setInterval(() => forceTick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, [meeting.status]);
  const elapsed = elapsedSeconds(meeting.startedAt, Date.now());

  // 新しい行が来たら最下部へ自動スクロール。
  useEffect(() => {
    const el = liveScrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [liveLines]);

  if (meeting.status === "idle") return <PermissionGate />;

  const menuItems = [
    translationOpen
      ? { label: t.meeting.live.hideTranslation, icon: <TranslateIcon size={14} />, onSelect: () => showTranslation(false) }
      : {
          label: t.meeting.live.showTranslation,
          icon: <TranslateIcon size={14} />,
          disabled: !capturing,
          onSelect: () => {
            showTranslation(true);
            setWantTranslation(true);
          },
        },
    ...(translation.enabled
      ? [
          {
            label: t.meeting.live.stopTranslation,
            icon: <XIcon size={14} />,
            onSelect: () => {
              // 止めたらパネルも閉じる。開いたままだと、もう一度始める手段が画面に無いため。
              setWantTranslation(false);
              showTranslation(false);
              translation.stop();
            },
          },
        ]
      : []),
    {
      label: t.meeting.live.recordOnly,
      icon: <FileAudioIcon size={14} />,
      checked: recordOnly,
      disabled: !capturing,
      onSelect: () => setMeetingRecordOnly(!recordOnly),
    },
    {
      label: t.meeting.live.discard,
      icon: <TrashIcon size={14} />,
      danger: true,
      disabled: stopping,
      onSelect: () => setConfirmDiscard(true),
    },
  ];

  return (
    <div className="flex h-full min-h-full flex-col bg-bg">
      <header className="flex items-center gap-3 border-b border-line px-5 py-3">
        {/* In a narrow window the header keeps the controls and drops the icon and the title text (#357). */}
        <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl bg-brand/15 text-brand-light max-xl:hidden">
          <VideoIcon size={16} />
        </span>
        <h1 className="min-w-0 flex-1 truncate text-[15px] font-bold text-ink">
          <span className="max-xl:sr-only">{t.meeting.live.title}</span>
        </h1>

        {/* The language of the rest of the meeting (#357). It also works with "Save audio only". */}
        <div role="radiogroup" aria-label={t.meeting.live.language} className="flex shrink-0 rounded-ctl border border-border-2 bg-surface-2 p-0.5">
          {(["ja", "en"] as const).map((l) => (
            <button
              key={l}
              role="radio"
              aria-checked={meetingLanguage === l}
              disabled={!capturing || changingLanguage}
              onClick={() => void changeLanguage(l)}
              className={cx(
                "rounded-tag px-2 py-1 text-[12px] transition-colors disabled:opacity-60",
                meetingLanguage === l ? "bg-hover font-semibold text-ink" : "text-sub hover:text-body",
              )}
            >
              {t.settings.language.names[l]}
            </button>
          ))}
        </div>

        {/* 相手（システム音声）と自分（マイク）の音量。 */}
        <div className="flex h-8 shrink-0 items-center gap-2.5 rounded-full border border-border-2 bg-surface-2 px-3 text-[11px] text-sub">
          <span className="flex items-center gap-1.5 text-body">
            <SpeakerIcon size={13} />
            <span className="text-sub max-xl:sr-only">{t.meeting.live.other}</span>
            <LevelWave value={levels.system?.meter ?? 0} label={t.meeting.live.systemLevel} bars={8} maxHeight={12} />
          </span>
          <span aria-hidden="true" className="h-4 w-px bg-border-3" />
          {withoutMic ? (
            <span className="flex items-center gap-1.5 text-sub" title={t.meeting.live.micOff}>
              <MicIcon size={13} />
              <span className="max-xl:sr-only">{t.meeting.live.micOff}</span>
            </span>
          ) : (
            <span className="flex items-center gap-1.5 text-green">
              <MicIcon size={13} />
              <span className="text-sub max-xl:sr-only">{t.meeting.live.self}</span>
              <LevelWave value={levels.mic?.meter ?? 0} label={t.meeting.live.micLevel} bars={8} maxHeight={12} />
            </span>
          )}
        </div>

        <span className="flex shrink-0 items-center gap-2">
          <span className="h-2 w-2 animate-mjpulse rounded-full bg-live ring-[3px] ring-live/20" />
          <span className="font-mono text-[13px] text-ink tnum">{formatTimestamp(elapsed * 1000)}</span>
        </span>

        <Button
          variant="destructive"
          size="sm"
          className="shrink-0 whitespace-nowrap"
          icon={<StopIcon size={14} />}
          onClick={() => void stopMeeting()}
          disabled={stopping}
        >
          {stopping
            ? t.app.meetingBar.saving
            : recordOnly
              ? t.recording.stopAndSaveOnly
              : t.app.meetingBar.stopAndSave}
        </Button>
        <MoreMenu bordered width={220} items={menuItems} />
      </header>

      {meetingSilent && (
        <p role="alert" className="mx-5 mt-3 rounded-ctl border border-amber/30 bg-amber/10 px-3 py-2 text-[12px] text-amber">
          {withoutMic ? t.meeting.live.silentWarningNoMic : t.meeting.live.silentWarning}
        </p>
      )}

      <div className="flex min-h-0 flex-1">
        <section className="flex min-w-0 flex-1 flex-col">
          <div ref={liveScrollRef} className="min-h-0 flex-1 overflow-auto">
            <div className="mx-auto w-full max-w-[720px] px-8 pb-6 pt-6">
              <h2
                className="border-b border-line pb-2 text-[11px] font-medium text-muted"
                style={{ letterSpacing: ".08em" }}
              >
                {t.meeting.live.transcriptLabel}
              </h2>
              {liveLines.length > 0 ? (
                // ライブ文字起こしは使い捨ての下書き。保存時に話者分離つきの 2 トラックで作り直す。
                // 会議には何人もいるので、行に「相手／自分」は付けず、発言ごとに細い線で区切る。
                liveLines.map((l, i) => (
                  <p
                    key={l.id}
                    className={cx(
                      "border-b border-line py-3 text-[14px] leading-[1.7]",
                      l.committed ? "text-speech" : "text-muted",
                    )}
                  >
                    {l.text}
                    {!l.committed && i === liveLines.length - 1 && (
                      <span className="ml-1 inline-block h-3.5 w-0.5 animate-mjpulse bg-brand align-middle" />
                    )}
                  </p>
                ))
              ) : liveUnavailable ? (
                // モデルが無いとライブ文字起こしは出ない（#112）。待たせずにそう言う。
                <div className="pt-8">
                  {liveModels.ready === false ? (
                    <ModelSetupCard variant="live" />
                  ) : (
                    <p className="text-center text-[13px] leading-relaxed text-muted">{t.setup.readyNextMeeting}</p>
                  )}
                </div>
              ) : (
                <div className="flex flex-col items-center gap-2.5 pt-16 text-center">
                  <span className="h-2 w-2 animate-mjpulse rounded-full bg-live" />
                  <span className="text-[13px] text-body">{t.meeting.live.empty}</span>
                </div>
              )}
            </div>
          </div>
          {liveLines.length > 0 && (
            <p className="shrink-0 border-t border-line px-5 py-2 text-center text-[11px] text-faint">
              {recordOnly ? t.meeting.live.draftFooterRecordOnly : t.meeting.live.draftFooter}
            </p>
          )}
        </section>

        {translationOpen && (
          <LiveTranslationPanel
            translation={translation}
            target={translationTarget}
            setTarget={setTranslationTarget}
            capturing={capturing}
            model={translationModel}
            onDownload={async () => {
              setWantTranslation(true);
              await startModelDownload(TRANSLATION_MODEL_FILE);
            }}
            onClose={() => showTranslation(false)}
            sourceLanguage={meetingLanguage}
            supported={translationSupported}
          />
        )}
      </div>

      <ConfirmDialog
        // 確認中に保存が始まったら（3 時間の自動停止など）閉じる。
        open={confirmDiscard && capturing}
        title={t.meeting.discardConfirm.title}
        body={t.meeting.discardConfirm.body}
        confirmLabel={t.meeting.discardConfirm.confirm}
        cancelLabel={t.meeting.discardConfirm.keep}
        onConfirm={() => {
          setConfirmDiscard(false);
          if (!capturing) return;
          // 会議画面に残ると許可の画面が出て、そこから次の記録を始めかねないのでホームへ戻る。
          void discardMeeting().then(() => navigate({ view: "home" }));
        }}
        onCancel={() => setConfirmDiscard(false)}
      />
    </div>
  );
}

/**
 * 録音していないときの画面。ホームの「オンライン会議」で許可が無かったときにここへ来る。
 * mojiroku に戻ってきたら（ウィンドウが前に出たら）許可を確かめ直し、取れていればそのまま記録を始める。
 * システム設定を開いたのに許可が確かめられないときは、再起動を勧める（macOS は再起動まで反映しないことが多い）。
 */
function PermissionGate() {
  const { startMeeting, peekDeniedMeeting, mic, toast } = useApp();
  const { t } = useI18n();
  const copy = t.meeting.permission;
  // null = 確かめ中。許可があるのにここへ来たとき（ほかの経路から）は、開始ボタンだけを出す。
  const [granted, setGranted] = useState<boolean | null>(null);
  const [openedSettings, setOpenedSettings] = useState(false);
  const [notYet, setNotYet] = useState(false);
  const busy = useRef(false);
  // 確かめている間に会議画面を離れたら、結果が出ても始めない（ほかの画面で録音が始まってしまう）。
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  // 許可が無い画面を出したあとだけ、戻ってきたときに自動で始める（許可済みの画面では押すまで始めない）。
  const waitingForGrant = useRef(false);
  const start = useCallback(async () => {
    // マイク録音中は会議を始めない（ホームのカードと同じ）。
    if (mic) {
      toast(t.home.micBusy, "info");
      return;
    }
    // ホームの予定カードから来たときは、その予定の題名で始める（許可が無いあいだに予定が終わっていることがある）。
    // 「自分の声は録音しない」も引き継ぐ（#349）。
    // 読むだけで消さない。始まったら startMeeting が消す（失敗したら次に押したときも同じ題名で始める）。
    const denied = peekDeniedMeeting();
    const r = await startMeeting(denied.title, denied.withoutMic);
    // 直前の確認では許可があったのに、始めるときの確認で断られた（取り消された等）。手順の画面に戻す。
    if (r === "denied" && mounted.current) {
      waitingForGrant.current = true;
      setGranted(false);
    }
  }, [mic, toast, t, startMeeting, peekDeniedMeeting]);
  // 再起動するとマイク録音の途中のファイルは消える（次の起動で .spool を片づける）ので、録音中は再起動させない。
  const restart = useCallback(() => {
    if (mic) return;
    relaunch().catch(() => toast(copy.restartFailed, "error"));
  }, [mic, toast, copy]);

  const check = useCallback(
    async (autoStart: boolean): Promise<boolean> => {
      if (busy.current) return false;
      busy.current = true;
      try {
        let ok = false;
        try {
          ok = await checkSystemAudioPermission();
        } catch {
          /* 確かめられないときは未許可として扱う */
        }
        if (!mounted.current) return ok;
        setGranted(ok);
        if (ok && autoStart) {
          waitingForGrant.current = false;
          await start();
        } else if (!ok) {
          waitingForGrant.current = true;
          if (openedSettings) setNotYet(true);
        }
        return ok;
      } finally {
        busy.current = false;
      }
    },
    [start, openedSettings],
  );

  useEffect(() => {
    void check(false);
    // 最初の 1 回だけ。以降はウィンドウが前に出たときに確かめ直す。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    const onFocus = () => void check(waitingForGrant.current);
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [check]);

  const openSettings = () => {
    setOpenedSettings(true);
    void openUrl(SCREEN_CAPTURE_SETTINGS).catch(() => toast(copy.openSettingsFailed, "error"));
  };

  if (granted === null) return null;

  if (granted) {
    return (
      <div className="flex min-h-full items-center justify-center px-8 py-12">
        <div className="w-full max-w-[440px] rounded-win border border-border bg-surface p-7 text-center">
          <span className="mx-auto flex h-12 w-12 items-center justify-center rounded-win bg-brand/15 text-brand-light">
            <VideoIcon size={22} />
          </span>
          <h1 className="mt-4 text-[18px] font-bold text-ink">{t.meeting.idle.title}</h1>
          <p className="mt-2 text-[13px] leading-relaxed text-muted">
            {peekDeniedMeeting().withoutMic ? t.home.withoutMic.desc : t.meeting.idle.desc}
          </p>
          <Button variant="primary" className="mt-6" onClick={() => void start()}>
            {t.meeting.idle.start}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-full items-center justify-center px-8 py-12">
      <div className="w-full max-w-[440px] rounded-win border border-border bg-surface p-7">
        <span className="flex h-11 w-11 items-center justify-center rounded-win bg-amber/15 text-amber">
          <ShieldIcon size={20} />
        </span>
        <h1 className="mt-4 text-[18px] font-bold text-ink">{copy.title}</h1>
        <p className="mt-2 text-[13px] leading-relaxed text-muted">{copy.desc}</p>
        <ol className="mt-4 flex flex-col gap-2.5">
          {copy.steps.map((s, i) => (
            <li key={s} className="flex items-center gap-2.5 text-[13px] text-body">
              <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-surface-2 text-[11px] text-sub tnum">
                {i + 1}
              </span>
              {s}
            </li>
          ))}
        </ol>

        {notYet ? (
          <>
            <div role="status" className="mt-5 rounded-card border border-amber/30 bg-amber/10 px-4 py-3">
              <div className="text-[13px] font-medium text-amber">{copy.notYetTitle}</div>
              <p className="mt-1 text-[12px] leading-relaxed text-muted">{copy.notYetBody}</p>
              {mic && <p className="mt-1 text-[12px] leading-relaxed text-amber">{copy.restartMicBusy}</p>}
            </div>
            <div className="mt-4 flex gap-2">
              <Button variant="primary" disabled={!!mic} onClick={restart}>
                {copy.restart}
              </Button>
              <Button variant="secondary" onClick={openSettings}>
                {copy.openSettings}
              </Button>
            </div>
          </>
        ) : (
          <>
            <div className="mt-5 flex gap-2">
              <Button variant="primary" onClick={openSettings}>
                {copy.openSettings}
              </Button>
              <Button
                variant="ghost"
                onClick={() => {
                  setOpenedSettings(true);
                  void check(true).then((ok) => {
                    if (!ok) setNotYet(true);
                  });
                }}
              >
                {copy.start}
              </Button>
            </div>
            <p className="mt-4 flex items-start gap-2 rounded-card border border-border-2 bg-surface-2 px-3 py-2.5 text-[12px] leading-relaxed text-muted">
              <Spinner size={12} className="mt-[3px] shrink-0" />
              {copy.waiting}
            </p>
          </>
        )}
      </div>
    </div>
  );
}
