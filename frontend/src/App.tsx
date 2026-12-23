import { useCallback, useEffect, useRef, useState } from "react";
import { AppCtx, type MeetingState, type MeetingStartResult, type MicSession, type Route, type ToastAction, type ToastKind } from "@/lib/app";
import { I18nCtx, detectLocale, dicts, resolveLocale, translateError, useI18n, type Locale } from "@/i18n";
import { cx } from "@/lib/cx";
import { clearJobStart, markJobStart, markStageStart } from "@/lib/jobClock";
import { isJobShown } from "@/lib/jobFocus";
import { longRecordingAction } from "@/lib/longRecording";
import {
  cancelMeetingRecording,
  checkSystemAudioPermission,
  clearPendingMeeting,
  getPendingMeeting,
  getSettings,
  listJobs,
  listRecordingRows,
  resolveMeetingTitle,
  setSettings,
  startMeetingRecording,
  startMicRecording,
  stopMeetingRecording,
  useJobUpdate,
  useMeetingStarting,
  useMeetingLiveSnapshot,
  type LiveSnapshot,
} from "@/lib/tauri";
import {
  effectiveTranscribeLanguage,
  elapsedSeconds,
  recordingTitle,
  TITLE_JOB_KIND,
  TRANSLATE_JOB_KIND,
  type RecordingRow,
  type StartingMeeting,
} from "@/lib/types";
import { Sidebar } from "@/components/Sidebar";
import { CheckIcon, VideoIcon, XIcon } from "@/components/icons";

import { HomeView } from "@/features/home/HomeView";
import { RecordingView } from "@/features/recording/RecordingView";
import { HistoryView } from "@/features/history/HistoryView";
import { DetailView } from "@/features/detail/DetailView";
import { SettingsView } from "@/features/settings/SettingsView";
import { MeetingView } from "@/features/meeting/MeetingView";
import { SpeakersView } from "@/features/speakers/SpeakersView";
import { SeriesDigest } from "@/features/digest/SeriesDigest";
import { useLiveTranslation } from "@/lib/useLiveTranslation";
import type { TranslationTarget } from "@/lib/liveTranslation";

interface ToastItem {
  id: number;
  message: string;
  kind: ToastKind;
  action?: ToastAction;
}

function App() {
  const [route, setRoute] = useState<Route>({ view: "home" });
  const [recents, setRecents] = useState<RecordingRow[]>([]);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const toastSeq = useRef(0);
  // UI 言語。真実は settings.json（起動時に load）。未確定の間は OS 言語で描画し、
  // 確定後に上書きする（ちらつき最小化）。
  const [lang, setLangState] = useState<Locale>(detectLocale);
  // Provider の内側でない App 本体（toast 文言など）用に辞書を直接引く。
  const t = dicts[lang];
  // 会議録音はアプリ全体の状態（録音実体はバックエンドに常駐し、画面遷移で消えない）。
  const [meeting, setMeeting] = useState<MeetingState>({ status: "idle", startedAt: null, title: null });
  // マイク録音（録音中もほかの画面へ移れるよう、画面の外で持つ）。
  const [mic, setMic] = useState<MicSession | null>(null);
  const [liveSnapshot, setLiveSnapshot] = useState<LiveSnapshot | null>(null);
  const [translationTarget, setTranslationTarget] = useState<TranslationTarget>(lang);
  const [meetingLanguage, setMeetingLanguage] = useState<TranslationTarget | null>(null);
  const translation = useLiveTranslation(meeting.status === "capturing", liveSnapshot);
  // stopMeeting の中で今の翻訳の状態を読むため（useCallback の中の translation は古いことがある）。
  const translationNow = useRef(translation);
  translationNow.current = translation;
  const languageNow = useRef({ meetingLanguage, translationTarget });
  languageNow.current = { meetingLanguage, translationTarget };
  // A language change of the running meeting (#357). Only a real change moves the target off the
  // new language, as at the start, and a running translation goes on in the new target.
  const applyMeetingLanguage = useCallback((language: TranslationTarget) => {
    const now = languageNow.current;
    if (now.meetingLanguage === language) return;
    // Also while the translation is off, so that turning it on later leaves the old lines out.
    translationNow.current.switchLanguage(language);
    now.meetingLanguage = language;
    setMeetingLanguage(language);
    if (now.translationTarget !== language) return;
    const target = language === "ja" ? "en" : "ja";
    now.translationTarget = target;
    setTranslationTarget(target);
    if (translationNow.current.enabled) translationNow.current.start(target);
  }, []);
  // 止めて保存が断られて記録に戻ったとき、止める前に翻訳していたなら始め直す。
  // 画面（パネルが開いているか、会議画面を出しているか）に関係なく App が覚えておく。
  const [resumeTranslation, setResumeTranslation] = useState(false);
  useMeetingLiveSnapshot((snapshot) => {
    if (meetingRef.current.status === "capturing") setLiveSnapshot(snapshot);
  });
  const meetingRef = useRef(meeting);
  meetingRef.current = meeting;
  // 開始処理は許可確認→開始の間に await を挟むので、status が capturing になる前に
  // 連打されると二重に start_meeting_recording を呼びうる。同期 ref で多重起動を防ぐ。
  const startingRef = useRef(false);
  // 開始処理中か（画面に出す用）。この間にホームの別のカードで 2 本目の録音を始めないため。
  const [meetingStarting, setMeetingStarting] = useState(false);

  // 進行中ジョブ（pending|running）を持つ録音 id の集合。サイドバー最近の処理中ドット用（ADR-0024）。
  const [activeJobIds, setActiveJobIds] = useState<Set<string>>(new Set());

  // 会議開始の自動録音プロンプト（ADR-0026）。スケジューラが発火した会議を保持し、あれば
  // フロートカードで「録音する?」を出す。ライブ購読＋初期化時の取りこぼし回収の二段構え。
  const [pendingMeeting, setPendingMeeting] = useState<StartingMeeting | null>(null);
  const promptBusyRef = useRef(false);
  useMeetingStarting((m) => setPendingMeeting(m));
  useEffect(() => {
    // 通知が発火した時にウィンドウが購読していなくても、開いた時点で拾う。
    getPendingMeeting()
      .then((m) => {
        if (m) setPendingMeeting(m);
      })
      .catch(() => {
        /* スケジューラ未初期化などは無視 */
      });
  }, []);

  const refreshRecents = useCallback(() => {
    listRecordingRows()
      .then(setRecents)
      .catch(() => {
        /* 履歴未初期化などは無視（サイドバーは空のまま） */
      });
  }, []);

  useEffect(() => {
    refreshRecents();
  }, [refreshRecents]);

  // 起動時に進行中ジョブを拾って処理中ドットの初期状態にする（バックグラウンド継続の可視化）。
  useEffect(() => {
    listJobs()
      .then((jobs) =>
        setActiveJobIds(
          new Set(
            jobs
              .filter((j) => j.status === "pending" || j.status === "running")
              .map((j) => j.recording_id),
          ),
        ),
      )
      .catch(() => {});
  }, []);

  // 起動時に settings.json から言語を確定。未設定（初回起動 / 旧バージョンからの更新）なら
  // OS 言語で解決して書き戻す（以後 navigator.language に依存しない）。
  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const s = await getSettings();
        const resolved = resolveLocale(s.language);
        if (!active) return;
        setLangState(resolved);
        if (s.language !== resolved) {
          await setSettings({ ...s, language: resolved });
        }
      } catch {
        /* 設定が読めなくても OS 言語のまま動作継続 */
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  // 言語切替（設定画面から呼ばれる）。state を即反映し、settings.json へは
  // 「読み直し → language だけ差し替え」の read-modify-write で保存（他フィールドの巻き戻し防止）。
  const setLang = useCallback((next: Locale) => {
    setLangState(next);
    void (async () => {
      try {
        const cur = await getSettings();
        await setSettings({ ...cur, language: next });
      } catch {
        /* 保存失敗でも表示言語は切り替わる。次回起動時は旧言語に戻る */
      }
    })();
  }, []);

  const navigate = useCallback((next: Route) => {
    setRoute(next);
    // メイン領域を上端へ
    document.getElementById("mj-main")?.scrollTo({ top: 0 });
  }, []);

  const dropToast = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const toast = useCallback((message: string, kind: ToastKind = "info", action?: ToastAction) => {
    const id = ++toastSeq.current;
    setToasts((t) => [...t, { id, message, kind, action }]);
    // 押せるボタンがあるときは長めに残す。
    window.setTimeout(() => dropToast(id), action ? 6000 : 2200);
  }, [dropToast]);
  // 完了トーストに録音名を出すため、サイドバーの一覧を同期で引けるようにしておく。
  const recentsRef = useRef<RecordingRow[]>([]);
  recentsRef.current = recents;

  // アプリ全体の job://update 購読（ADR-0024）。完了/失敗トースト＋最近更新＋処理中ドットの増減を
  // 一手に扱う。DetailView は自分のビュー更新に専念し、トーストはここへ集約（二重通知を避ける）。
  useJobUpdate((u) => {
    // タイトル自動生成は裏方。付いたらサイドバーの名前だけ更新する。
    if (u.kind === TITLE_JOB_KIND) {
      if (u.status === "done") refreshRecents();
      return;
    }
    // 文字起こしの翻訳（ADR-0062）も裏方。進み具合は詳細画面だけが描く。
    if (u.kind === TRANSLATE_JOB_KIND) return;
    const active = u.status === "pending" || u.status === "running";
    setActiveJobIds((prev) => {
      const next = new Set(prev);
      if (active) next.add(u.recording_id);
      else next.delete(u.recording_id);
      return next;
    });
    // 経過時間の起点を画面から独立して確定/破棄（DetailView がどの画面から開いても継続表示できる）。
    // 実処理に入った段（queued=permit 待ちを除く running）で種を蒔き、終了で捨てる。
    if (u.status === "running" && u.stage !== "queued") {
      markJobStart(u.job_id);
      // ETA の起点は「実進捗が出た最初の tick」(done>0 かつ total あり)。ステージ入場では
      // なくこの瞬間を起点にして固定オーバーヘッド(モデル読込等)を残り時間から除く。
      if (u.stage && u.total != null && u.done > 0) {
        markStageStart(u.job_id, u.stage);
      }
    } else if (u.status === "done" || u.status === "failed" || u.status === "canceled") {
      clearJobStart(u.job_id);
    }
    // 状態（失敗など）をサイドバーに反映する。
    if (u.status === "done" || u.status === "failed" || u.status === "canceled") refreshRecents();
    if (u.status === "canceled") {
      toast(t.job.canceledToast, "info");
    } else if (u.status === "done") {
      // 録音名と「開く」を出す（どの録音が終わったか分かるように）。名前が分からないときは従来の文言。
      const row = recentsRef.current.find((r) => r.recording.id === u.recording_id);
      const name = row ? recordingTitle(row.recording, lang) : null;
      const message =
        u.kind === "diarize"
          ? name ? t.job.diarizeCompletedNamed(name) : t.job.diarizeCompleted
          : name ? t.job.transcribeCompletedNamed(name) : t.job.transcribeCompleted;
      toast(message, "success", {
        label: t.job.open,
        onClick: () => navigate({ view: "detail", id: u.recording_id }),
      });
    } else if (u.status === "failed") {
      // 詳細画面がこのジョブを表示しているなら、そちらの赤枠（再試行つき）だけにする（#107）。
      if (!isJobShown(u.job_id)) {
        toast(u.error ? translateError(u.error, t) : t.job.failedToast, "error");
      }
    }
  });

  // 会議録音: 許可確認 → キャプチャ開始。画面遷移は呼び出し側に任せる（idle のときだけ開始）。
  // 許可が無くて始められなかったときの題名。許可の画面から始めるときだけ使う（予定はもう終わっていることがある）。
  // 会議画面を離れたら捨てる。ほかの経路の開始には使わない。
  // 「自分の声は録音しない」も同じく持ち越す（許可の画面から始めてもマイクを録らない・#349）。
  const deniedRef = useRef<{ title: string | null; withoutMic: boolean }>({ title: null, withoutMic: false });
  const peekDeniedMeeting = useCallback(() => deniedRef.current, []);
  useEffect(() => {
    if (route.view !== "meeting") deniedRef.current = { title: null, withoutMic: false };
  }, [route.view]);
  const startMeeting = useCallback(async (requested?: string | null, withoutMic = false): Promise<MeetingStartResult> => {
    if (meetingRef.current.status !== "idle" || startingRef.current) return "started";
    const title = requested ?? null;
    startingRef.current = true;
    setMeetingStarting(true);
    try {
      let granted = false;
      try {
        granted = await checkSystemAudioPermission();
      } catch {
        /* 取得失敗時は未許可として扱う */
      }
      // 許可が無ければ会議画面が手順を出す（トーストは出さない）。
      if (!granted) {
        deniedRef.current = { title, withoutMic };
        return "denied";
      }
      // 呼び出し側が題名を指定しなければ、進行中のカレンダー予定から解決する。
      // 「まだ進行中か」の判定は Rust（resolve_meeting_title）が持つ。ここで
      // start / end を比べると scheduler.rs の窓と二重定義になるので、比べない。
      // 解決に失敗しても録音は始める（題名は既定の「会議」に落ちるだけ）。
      let resolved = title ?? null;
      if (resolved === null) {
        try {
          resolved = await resolveMeetingTitle();
        } catch {
          /* 題名が無いだけなので録音は続ける */
        }
      }
      // start_meeting_recording snapshots the same setting for the live worker, so read it just
      // before. Only used to warn when it equals the translation target (#195).
      let language: TranslationTarget | null = null;
      try {
        language = effectiveTranscribeLanguage(await getSettings());
      } catch {
        /* no warning is shown; recording still starts */
      }
      await startMeetingRecording(withoutMic);
      deniedRef.current = { title: null, withoutMic: false };
      setMeetingLanguage(language);
      // 翻訳先が文字起こしと同じ言語なら、もう一方にしておく（開いてすぐ同じ言語へ訳し始めないように）。
      if (language) setTranslationTarget((cur) => (cur === language ? (language === "ja" ? "en" : "ja") : cur));
      translation.reset();
      setLiveSnapshot(null);
      setMeeting({ status: "capturing", startedAt: Date.now(), title: resolved, withoutMic });
      if (resolved !== null) {
        // 予定を消費したのでプロンプトを畳む（recordPendingMeeting と同じ扱い）。
        // 残すと、この録音を止めた後に同じ予定のプロンプトがまた出る。
        setPendingMeeting(null);
        void clearPendingMeeting();
      }
      return "started";
    } catch (e) {
      toast(translateError(e, t), "error");
      return "error";
    } finally {
      startingRef.current = false;
      setMeetingStarting(false);
    }
  }, [toast, t]);

  // 会議録音: 停止 → デュアルトラック文字起こし保存 → 詳細へ。
  const stopMeeting = useCallback(async () => {
    if (meetingRef.current.status !== "capturing") return;
    const wasTranslating = translationNow.current.enabled || translationNow.current.starting;
    translation.stop();
    const translations = translation.completed();
    meetingRef.current = { ...meetingRef.current, status: "stopping" };
    setMeeting(meetingRef.current);
    try {
      const res = await stopMeetingRecording(
        meetingRef.current.title,
        translations,
        meetingRef.current.recordOnly ?? false,
      );
      setMeeting({ status: "idle", startedAt: null, title: null });
      refreshRecents();
      navigate({ view: "detail", id: res.recording_id });
    } catch (e) {
      if (String(e).startsWith("translation.history_invalid:")) {
        meetingRef.current = { ...meetingRef.current, status: "capturing" };
        setMeeting(meetingRef.current);
        if (wasTranslating) setResumeTranslation(true);
        toast(t.meeting.translation.saveInvalid, "error");
        navigate({ view: "meeting" });
        return;
      }
      toast(translateError(e, t), "error");
      setMeeting({ status: "idle", startedAt: null, title: null });
      navigate({ view: "home" });
    }
  }, [toast, refreshRecents, navigate, t]);

  const setMeetingRecordOnly = useCallback((recordOnly: boolean) => {
    if (meetingRef.current.status !== "capturing") return;
    meetingRef.current = { ...meetingRef.current, recordOnly };
    setMeeting(meetingRef.current);
  }, []);

  useEffect(() => {
    if (!resumeTranslation || meeting.status !== "capturing") return;
    setResumeTranslation(false);
    translation.start(translationTarget);
  }, [resumeTranslation, meeting.status, translation, translationTarget]);

  // 会議録音: 破棄（保存しない）。誤開始のやり直し用。
  const discardMeeting = useCallback(async () => {
    // 保存が始まったあと（stopping）は捨てない。保存と取り消しが同時に走る。
    if (meetingRef.current.status !== "capturing") return;
    translation.reset();
    setLiveSnapshot(null);
    setMeeting({ status: "idle", startedAt: null, title: null });
    try {
      await cancelMeetingRecording();
    } catch {
      /* 既に解放済みなどは無視 */
    }
  }, []);

  // 長尺ガード（メモリ保護・遷移しても効くようアプリ全体で監視）。
  // 90 分で一度だけ警告、3 時間で一度だけ自動的に「停止して保存」（データは失わない）。
  // 保存が断られて録音が続いても、同じ録音では自動停止を繰り返さない（#228）。
  const longWarnedRef = useRef(false);
  const autoStopTriedRef = useRef<number | null>(null);
  useEffect(() => {
    if (meeting.status !== "capturing" || meeting.startedAt == null) {
      // 保存中（stopping）は一時的なので、断られて capturing に戻った時のために記録を残す。
      if (meeting.status === "idle") {
        longWarnedRef.current = false;
        autoStopTriedRef.current = null;
      }
      return;
    }
    const started = meeting.startedAt;
    const timer = window.setInterval(() => {
      // Stop & save may have begun before this effect's cleanup ran; then this tick neither
      // stops nor counts as the one auto-stop.
      if (meetingRef.current.status !== "capturing") return;
      const action = longRecordingAction(elapsedSeconds(started, Date.now()), {
        warned: longWarnedRef.current,
        autoStopTried: autoStopTriedRef.current === started,
      });
      if (action === "auto-stop") {
        autoStopTriedRef.current = started;
        toast(t.app.autoStopAtLimit, "info");
        void stopMeeting();
      } else if (action === "warn") {
        longWarnedRef.current = true;
        toast(t.app.longRecordingWarn, "info");
      }
    }, 5000);
    return () => clearInterval(timer);
  }, [meeting.status, meeting.startedAt, toast, stopMeeting, t]);

  // プロンプトの「この会議を記録」= マイク録音開始＋予定タイトル＋話者分離 ON。
  const recordPendingMeeting = useCallback(async () => {
    if (promptBusyRef.current || !pendingMeeting) return;
    promptBusyRef.current = true;
    const title = pendingMeeting.title;
    try {
      await startMicRecording();
      setMic({ startedAt: Date.now(), diarize: true, title, recordOnly: false });
      navigate({ view: "recording" });
      setPendingMeeting(null);
      void clearPendingMeeting();
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      promptBusyRef.current = false;
    }
  }, [pendingMeeting, navigate, toast, t]);

  const dismissPendingMeeting = useCallback(() => {
    setPendingMeeting(null);
    void clearPendingMeeting();
  }, []);

  // 既に録音中（会議モード or マイク録音画面）のときはプロンプトを出さない（二重録音の誘発を避ける）。
  const showMeetingPrompt =
    !!pendingMeeting && meeting.status === "idle" && !mic;

  return (
    <I18nCtx.Provider value={{ lang, t: dicts[lang], setLang }}>
    <AppCtx.Provider
      value={{ route, navigate, toast, refreshRecents, meeting, meetingStarting, mic, setMic, startMeeting, peekDeniedMeeting, stopMeeting, setMeetingRecordOnly, discardMeeting, liveSnapshot, translation, translationTarget, setTranslationTarget, meetingLanguage, applyMeetingLanguage }}
    >
      <div className="flex h-screen w-screen overflow-hidden bg-bg text-body">
        <Sidebar recents={recents} activeJobIds={activeJobIds} />
        <main id="mj-main" className="min-w-0 flex-1 overflow-y-auto">
          <Router route={route} />
        </main>
      </div>


      {/* 会議開始の自動録音プロンプト（ADR-0026）。通知の受け皿＝クリックで録音開始。 */}
      {showMeetingPrompt && pendingMeeting && (
        <MeetingStartPrompt
          title={pendingMeeting.title}
          onRecord={() => void recordPendingMeeting()}
          onDismiss={dismissPendingMeeting}
        />
      )}

      {/* トースト */}
      <div className="pointer-events-none fixed bottom-5 left-1/2 z-[60] flex -translate-x-1/2 flex-col items-center gap-2">
        {toasts.map((t) => (
          <div
            key={t.id}
            className={cx(
              "animate-mjfade flex items-center gap-2 rounded-ctl border px-3.5 py-2 text-[13px] shadow-pop",
              t.kind === "error"
                ? "border-red/40 bg-surface text-red-light"
                : t.kind === "success"
                  ? "border-green/40 bg-surface text-green-light"
                  : "border-border-3 bg-surface text-body",
            )}
          >
            {t.kind === "success" && <CheckIcon size={15} className="text-green" />}
            {t.kind === "error" && <XIcon size={15} className="text-red-light" />}
            <span className={cx(t.kind === "success" && "text-body")}>{t.message}</span>
            {t.action && (
              <button
                onClick={() => {
                  t.action!.onClick();
                  dropToast(t.id);
                }}
                className="pointer-events-auto ml-2 rounded-md border border-green/40 px-2 py-0.5 text-[12px] text-green-light transition-colors hover:bg-green/10"
              >
                {t.action.label}
              </button>
            )}
          </div>
        ))}
      </div>
    </AppCtx.Provider>
    </I18nCtx.Provider>
  );
}

/**
 * 会議開始の自動録音プロンプト（ADR-0026）。予定開始時にフロート表示し、
 * 「この会議を記録」で予定名をタイトルにして会議の記録を始める。通知（バナー）と同じ受け皿を UI 側にも置く。
 */
function MeetingStartPrompt({
  title,
  onRecord,
  onDismiss,
}: {
  title: string;
  onRecord: () => void;
  onDismiss: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="fixed bottom-5 right-5 z-[58] w-[320px] max-w-[calc(100vw-2.5rem)]">
      <div className="rounded-win border border-border-3 bg-surface p-4 shadow-pop">
        <div className="flex items-start gap-3">
          <span className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-brand/15 text-brand-light">
            <VideoIcon size={16} />
          </span>
          <div className="min-w-0">
            <p className="text-[13px] font-semibold text-ink">{t.app.meetingStartPrompt.heading}</p>
            <p className="mt-0.5 truncate text-[13px] text-body">
              {t.app.meetingStartPrompt.body(title)}
            </p>
          </div>
        </div>
        <div className="mt-3.5 flex justify-end gap-2">
          <button
            onClick={onDismiss}
            className="rounded-btn border border-border-2 bg-surface-2 px-3 py-1.5 text-[12px] text-body transition-colors hover:bg-hover"
          >
            {t.app.meetingStartPrompt.dismiss}
          </button>
          <button
            onClick={onRecord}
            className="bg-brand-gradient inline-flex items-center gap-1.5 rounded-btn px-3 py-1.5 text-[12px] font-medium text-on-brand transition-[filter] hover:brightness-110"
          >
            <VideoIcon size={13} />
            {t.app.meetingStartPrompt.record}
          </button>
        </div>
      </div>
    </div>
  );
}

function Router({ route }: { route: Route }) {
  switch (route.view) {
    case "home":
      return <HomeView />;
    case "recording":
      return <RecordingView />;
    case "history":
      return <HistoryView />;
    case "detail":
      // key で録音ごとに作り直す。再生位置・追従・検索・中断中などの画面内の状態を、
      // 別の録音へ持ち越さないため（#110 レビュー）。
      return route.id ? <DetailView key={route.id} id={route.id} /> : <HomeView />;
    case "settings":
      return <SettingsView section={route.section} />;
    case "meeting":
      return <MeetingView />;
    case "speakers":
      return <SpeakersView />;
    case "digest":
      // 開いた録音の定例のまとめ（#431）。id は戻り先にもなる。
      return route.id ? <SeriesDigest key={route.id} recordingId={route.id} /> : <HomeView />;
    default:
      return <HomeView />;
  }
}

export default App;
