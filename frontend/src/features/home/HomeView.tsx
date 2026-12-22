// ホーム＝「新しい録音」（#115、2026-12 の UI 見直し）。場面を 3 つから選ぶ（オンライン会議 /
// 対面・ひとりで / 音声ファイル）→ 音声だけ保存 → これからの予定。最近の録音はサイドバーにだけ置く。
// 会議の入口はここだけ（サイドバーの「会議モード」は無くした）。話者分離の既定は設定 › 一般。
// 会議録音はアプリ全体の状態（useApp().meeting）。記録中は二重録音を避けてほかの 2 つは押せない。
import { useCallback, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useApp } from "@/lib/app";
import { ModelSetupCard } from "@/features/setup/ModelSetup";
import { cx } from "@/lib/cx";
import { translateError, useI18n } from "@/i18n";
import { listCalendarEvents, startMicRecording, transcribeFile } from "@/lib/tauri";
import { getDiarizePref } from "@/lib/prefs";
import { useElapsed } from "@/lib/useElapsed";
import { formatEventTime, formatTimestamp, type CalendarEvent } from "@/lib/types";
import { Toggle } from "@/components/ui";
import { CalendarIcon, FileAudioIcon, MicIcon, VideoIcon } from "@/components/icons";
import { OpenTodos } from "./OpenTodos";

/** 終了時刻の無い予定は、開始からこの時間は「進行中」とみなす。 */
const OPEN_ENDED_MS = 60 * 60 * 1000;

/** これから・進行中の予定（終わったものは除く）。 */
export function upcomingEvents(evs: CalendarEvent[], now: number): CalendarEvent[] {
  return evs.filter((e) => {
    const start = new Date(e.start).getTime();
    const end = e.end ? new Date(e.end).getTime() : start + OPEN_ENDED_MS;
    return end >= now;
  });
}

// 足すときは Rust 側の取り込み許可リスト（src-tauri/src/commands/mod.rs の IMPORT_EXTENSIONS）にも足す。
const AUDIO_EXT = ["mp3", "wav", "m4a", "aac", "aiff", "flac", "ogg"];
const isAudio = (p: string) => AUDIO_EXT.some((x) => p.toLowerCase().endsWith(`.${x}`));

export function HomeView() {
  const { navigate, toast, refreshRecents, meeting, meetingStarting, mic, setMic, startMeeting } = useApp();
  const { t, lang } = useI18n();
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  useEffect(() => {
    // カレンダー未連携はエラーで返る。そのときは予定の欄ごと出さない。
    listCalendarEvents()
      .then((evs) => setEvents(upcomingEvents(evs, Date.now()).slice(0, 3)))
      .catch(() => setEvents([]));
  }, []);
  // 音声だけ保存（後から文字起こし・ADR-0024 増分5）。ON のとき停止/取込は録音行だけ作りジョブは積まない。
  const [recordOnly, setRecordOnly] = useState(false);
  // 自分の声は録音しない（#349）。オンライン会議にだけ効く。覚えない（次の会議で声が抜けないように）。
  const [withoutMic, setWithoutMic] = useState(false);
  const [busy, setBusy] = useState(false);
  const [dragOver, setDragOver] = useState(false);

  // drag&drop のクロージャから最新 recordOnly / busy / 会議状態を読むための ref
  const recordOnlyRef = useRef(recordOnly);
  recordOnlyRef.current = recordOnly;
  const busyRef = useRef(busy);
  busyRef.current = busy;
  // 録音中（会議 or マイク）は取り込みを始めない。
  const meetingActiveRef = useRef<false | "meeting" | "mic">(false);
  meetingActiveRef.current = meeting.status !== "idle" ? "meeting" : mic ? "mic" : false;

  // オンライン会議: idle なら開始 → 会議画面へ。記録中なら会議画面へ戻る。
  const beginMeeting = useCallback(async (title?: string) => {
    if (mic) {
      toast(t.home.micBusy, "info");
      return;
    }
    if (meeting.status !== "idle") {
      navigate({ view: "meeting" });
      return;
    }
    const r = await startMeeting(title, withoutMic);
    // started → 録音中ビュー、denied → 会議画面で許可の手順を出す（トーストは出さない。error はトースト済み）。
    if (r !== "error") navigate({ view: "meeting" });
  }, [meeting.status, mic, startMeeting, navigate, toast, t, withoutMic]);

  const runFile = useCallback(
    async (path: string) => {
      if (meetingActiveRef.current) {
        toast(meetingActiveRef.current === "mic" ? t.home.micBusy : t.home.meetingBusy, "info");
        return;
      }
      // ref を同期更新して二重起動を防ぐ（state 経由の再レンダー同期だけだと、
      // 同一イベント内に複数ハンドラが発火した場合に両方すり抜ける）。
      if (busyRef.current) return;
      busyRef.current = true;
      setBusy(true);
      try {
        const res = await transcribeFile(path, getDiarizePref(), recordOnlyRef.current);
        refreshRecents();
        navigate({ view: "detail", id: res.recording_id });
      } catch (e) {
        toast(translateError(e, t), "error");
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [navigate, toast, refreshRecents, t],
  );

  const pickFile = useCallback(async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [{ name: t.home.audioFilterName, extensions: AUDIO_EXT }],
    });
    if (typeof selected === "string") runFile(selected);
  }, [runFile, t]);

  // OS のドラッグ&ドロップ（Tauri webview イベント）。
  // unlisten は Promise で返るため、cleanup が解決前に走っても解除漏れしないよう
  // active フラグ + Promise 経由の解除にする（lib/tauri.ts の useTauriEvent と同じパターン）。
  useEffect(() => {
    let active = true;
    const unlistenP = getCurrentWebview().onDragDropEvent((e) => {
      if (!active) return;
      if (e.payload.type === "over" || e.payload.type === "enter") setDragOver(true);
      else if (e.payload.type === "leave") setDragOver(false);
      else if (e.payload.type === "drop") {
        setDragOver(false);
        if (busyRef.current) return; // 処理中はドロップを無視（二重起動防止）
        const p = e.payload.paths.find(isAudio);
        if (p) runFile(p);
        else if (e.payload.paths.length > 0)
          toast(t.home.unsupportedFile, "error");
      }
    });
    return () => {
      active = false;
      unlistenP.then((un) => un());
    };
  }, [runFile, toast, t]);

  const startMic = useCallback(async () => {
    if (mic) {
      navigate({ view: "recording" });
      return;
    }
    if (meeting.status !== "idle") {
      toast(t.home.meetingBusy, "info");
      return;
    }
    try {
      await startMicRecording();
      setMic({ startedAt: Date.now(), diarize: getDiarizePref(), recordOnly });
      navigate({ view: "recording" });
    } catch (e) {
      toast(translateError(e, t), "error");
    }
  }, [navigate, toast, recordOnly, meeting.status, mic, setMic, t]);

  const recording = meeting.status !== "idle";
  // 会議を始めている途中も、ほかのカードは押せない（2 本目の録音を始めないため）。
  const locked = busy || recording || meetingStarting;
  const elapsed = formatTimestamp(useElapsed(recording ? meeting.startedAt : null) * 1000);

  const card =
    "flex flex-col items-start gap-3 rounded-card border px-4 py-4 text-left transition-colors disabled:cursor-not-allowed disabled:opacity-45";

  return (
    <div className="mx-auto flex max-w-[760px] flex-col gap-6 px-8 py-10">
      <header>
        <h1 className="text-[22px] font-bold text-ink">{t.home.title}</h1>
      </header>

      {/* 初回だけ: 文字起こしモデルの準備（#112）。揃っていれば何も出さない。 */}
      <ModelSetupCard variant="home" />

      <section className="flex flex-col gap-3">
        <h2 className="px-1 text-[13px] font-semibold text-sub">{t.home.scenePrompt}</h2>
        <div className="grid grid-cols-3 gap-3">
          <button
            onClick={() => void beginMeeting()}
            disabled={meetingStarting}
            aria-busy={meetingStarting}
            className={cx(card, "border-brand bg-surface-2 hover:bg-hover")}
          >
            <SceneIcon className="bg-hover text-brand-light">
              <VideoIcon size={20} />
            </SceneIcon>
            <span className="min-w-0">
              <span className="block text-[15px] font-bold text-ink">{t.home.online.title}</span>
              {recording ? (
                <span className="mt-1 flex items-center gap-2 text-[12px] text-muted">
                  <span className="h-2 w-2 animate-mjpulse rounded-full bg-live ring-[3px] ring-live/20" />
                  {t.home.online.recording} · <span className="font-mono tnum">{elapsed}</span>
                </span>
              ) : (
                <span className="mt-1 block text-[12px] leading-relaxed text-muted">{t.home.online.desc}</span>
              )}
            </span>
            {recording && (
              <span className="bg-brand-gradient inline-flex h-8 items-center gap-2 rounded-btn px-4 text-[12px] font-medium text-on-brand">
                {t.app.meetingBar.backToMeeting}
              </span>
            )}
          </button>
          <button
            onClick={() => void startMic()}
            disabled={locked}
            className={cx(card, "border-border-2 bg-surface-2 hover:bg-hover disabled:hover:bg-surface-2")}
          >
            <SceneIcon className="bg-hover text-brand-light">
              <MicIcon size={20} />
            </SceneIcon>
            <span className="min-w-0">
              <span className="block text-[15px] font-bold text-ink">{t.home.inPerson.title}</span>
              <span className="mt-1 block text-[12px] leading-relaxed text-muted">
                {recording ? t.home.busyDesc : t.home.inPerson.desc}
              </span>
            </span>
          </button>
          <button
            onClick={() => void pickFile()}
            disabled={locked}
            className={cx(
              card,
              "border-border-2 bg-surface-2 hover:bg-hover disabled:hover:bg-surface-2",
              dragOver && "border-brand bg-selected",
            )}
          >
            <SceneIcon className="bg-hover text-brand-light">
              <FileAudioIcon size={20} />
            </SceneIcon>
            <span className="min-w-0">
              <span className="block text-[15px] font-bold text-ink">{t.home.file.title}</span>
              <span className="mt-1 block text-[12px] leading-relaxed text-muted">
                {recording ? t.home.busyDesc : t.home.file.desc}
              </span>
            </span>
          </button>
        </div>

        {/* 「音声だけ保存」は対面とファイル、「自分の声は録音しない」はオンライン会議と予定の記録に効く。 */}
        <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-1 text-[13px] text-body">
          <label
            className={cx("flex items-center gap-2", recording && "opacity-45")}
            title={t.home.recordOnly.desc}
          >
            <Toggle
              checked={recordOnly}
              onChange={setRecordOnly}
              disabled={locked}
              label={t.home.recordOnly.label}
            />
            {t.home.recordOnly.title}
          </label>
          <label
            className={cx("flex items-center gap-2", (recording || !!mic) && "opacity-45")}
            title={t.home.withoutMic.desc}
          >
            <Toggle
              checked={recording ? (meeting.withoutMic ?? false) : withoutMic}
              onChange={setWithoutMic}
              disabled={recording || meetingStarting || !!mic}
              label={t.home.withoutMic.title}
            />
            {t.home.withoutMic.title}
          </label>
        </div>
      </section>

      {/* これからの予定（カレンダー連携時だけ）。予定名で会議の記録を始められる。 */}
      {events.length > 0 && (
        <section>
          <h2 className="mb-2 flex items-center gap-2 text-[13px] font-semibold text-sub">
            <CalendarIcon size={14} />
            {t.home.upcoming}
          </h2>
          <ul className="overflow-hidden rounded-card border border-border bg-surface-2">
            {events.map((ev, i) => (
              <li
                key={ev.id + ev.start}
                className={cx("flex items-center gap-3 px-4 py-2.5", i > 0 && "border-t border-line")}
              >
                <span className="w-24 shrink-0 font-mono text-[12px] text-muted tnum">
                  {formatEventTime(ev.start, lang)}
                </span>
                <span className="min-w-0 flex-1 truncate text-[14px] text-ink">{ev.title}</span>
                <button
                  onClick={() => void beginMeeting(ev.title)}
                  disabled={recording}
                  className="h-8 shrink-0 rounded-ctl border border-border-2 px-3 text-[12px] text-body transition-colors hover:bg-hover disabled:opacity-45"
                >
                  {t.home.recordThisMeeting}
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <OpenTodos />
    </div>
  );
}

function SceneIcon({ className, children }: { className: string; children: React.ReactNode }) {
  return (
    <span className={cx("flex h-10 w-10 shrink-0 items-center justify-center rounded-ctl", className)}>
      {children}
    </span>
  );
}
