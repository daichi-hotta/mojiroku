// 録音の詳細。最も大きいビュー。右の列は無く、見出し・本文・再生バーが同じ 720px の列に並ぶ。
// 見出し（題・日時・尺・話者チップ・共有・…）→ タブ（議事録／文字起こし／翻訳）→ 下に固定した再生バー。
// 左サイドバーは App が描く。実機能: 取得 / 話者改名 / 話者訂正（発言単位）/ 要約生成 / 共有。
import { memo, useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { getJobStart, getStageStart, markJobStart } from "@/lib/jobClock";
import { setShownJob } from "@/lib/jobFocus";
import { inflightSummary, isDetailOpen, markDetailOpen, startSummary, type InflightSummary, isOldestInflight, subscribeInflight, onSummaryRestored, summaryRestored } from "@/lib/inflightSummaries";
import { useApp } from "@/lib/app";
import { cx } from "@/lib/cx";
import {
  cancelSummarize,
  isSummarizeCancelled,
  restorePreviousSummary,
  cancelJob,
  deleteRecording,
  diarizeRecording,
  generateTitle,
  getRecording,
  getSettings,
  listJobs,
  listSummaryTemplates,
  listLiveCaptions,
  listLiveTranslations,
  recordingAudioExports,
  recordingAudioSrc,
  renameRecording,
  seriesDigest,
  setActionItemDone,
  transcribeRecording,
  useJobUpdate,
  setSegmentSpeaker,
  setSegmentNewSpeaker,
  updateSegmentText,
  summarize,
  useSummarizeProgress,
} from "@/lib/tauri";
import { dicts, translateError, useI18n } from "@/i18n";
import {
  formatClockTime,
  formatDateWeekday,
  isMeetingSource,
  formatDurationHuman,
  recordingTitle,
  segmentAt,
  normalizeSegmentText,
  formatDuration,
  type ActionItem,
  type CustomTemplate,
  type Job,
  type Progress,
  type Settings,
  type RecordingDetail,
  type SavedLiveCaption,
  type Summary,
  type Segment,
  type Speaker,
  speakerChipStyle,
  speakerName,
  TITLE_JOB_KIND,
  TRANSLATE_JOB_KIND,
} from "@/lib/types";
import type { SavedLiveTranslation } from "@/lib/liveTranslation";
import {
  ConfirmDialog,
  MoreMenu,
  Spinner,
  TodoCheck,
  Toggle,
  type MoreMenuItem,
} from "@/components/ui";
import { EmptyState, TranscriptList } from "@/components/composite";
import {
  AlertIcon,
  ArrowUpRightIcon,
  CheckIcon,
  ClockIcon,
  PlusIcon,
  RefreshIcon,
  SearchIcon,
  SparklesIcon,
  XIcon,
} from "@/components/icons";
import { SpeakerChips } from "./SpeakerChips";
import { SharePopover } from "./SharePopover";
import { TemplateModal } from "./TemplateModal";
import { AskDrawer } from "./AskDrawer";
import { SavedTranslationRows } from "./SavedTranslations";
import { TranscriptTranslationBar } from "./TranscriptTranslationBar";
import { useTranscriptTranslation } from "@/lib/useTranscriptTranslation";
import { AudioPlayer, type AudioPlayerHandle } from "./AudioPlayer";
import { Markdown, renderInline } from "@/lib/markdown";
import { splitFlowSection, splitTodoSection, topicAt, topicPieces, type FlowTopic } from "@/lib/minutes";
import { getDiarizePref, setDiarizePref } from "@/lib/prefs";
import { findSummary } from "@/lib/templates";

function TabButton({
  active,
  onClick,
  children,
}: {
  active: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      onClick={onClick}
      className={cx(
        "-mb-px border-b-2 px-3 pb-2 pt-1 text-[13px] transition-colors",
        active ? "border-brand text-ink" : "border-transparent text-muted hover:text-body",
      )}
    >
      {children}
    </button>
  );
}

export function DetailView({ id }: { id: string }) {
  const { navigate, toast, refreshRecents } = useApp();
  const { t, lang } = useI18n();
  // 自分のテンプレート（Issue #324）。undefined = まだ読んでいない、null = 読めなかった
  // （「テンプレートから作成」を出さない）。
  const [customTemplates, setCustomTemplates] = useState<CustomTemplate[] | null>();
  useEffect(() => {
    listSummaryTemplates().then(
      (l) => setCustomTemplates(l.custom),
      () => setCustomTemplates(null),
    );
  }, []);
  const templatesLoading = customTemplates === undefined;
  const isBuiltin = (id: string) => id in t.detail.templateNames;
  const customTemplate = (id: string) => customTemplates?.find((c) => c.id === id);
  // 詳細画面の UI ラベル（テンプレ id → 表示名）。消した・読めない自分のテンプレートは「カスタム」（id は出さない）。
  // 読み込み中は空にして「カスタム」を一瞬も出さない。
  const templateLabel = (id: string): string =>
    t.detail.templateNames[id] ?? customTemplate(id)?.name ?? (templatesLoading ? "" : t.detail.customTemplate);
  const [detail, setDetail] = useState<RecordingDetail | null>(null);
  // この録音が定例の一部か（#431）。定例は題名で決まるので、題名が変わるたびに尋ね直す。
  const [hasSeries, setHasSeries] = useState(false);
  const savedTitle = detail?.recording.title;
  useEffect(() => {
    if (savedTitle === undefined) return; // まだ読み込んでいない
    let current = true;
    seriesDigest(id).then(
      (d) => current && setHasSeries(d !== null),
      () => current && setHasSeries(false),
    );
    return () => {
      current = false;
    };
  }, [id, savedTitle]);
  const transcriptTranslation = useTranscriptTranslation(id, detail?.transcript.segments ?? []);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // 保存を待っているやること（録音・テンプレ・位置。Issue #336）。
  const [pendingTodos, setPendingTodos] = useState<ReadonlySet<string>>(new Set());
  const [audioSrc, setAudioSrc] = useState<string | null>(null);
  // 書き出せる音声ファイルがあるか（文字起こしが無い録音でも共有メニューを開けるように）。
  const [hasAudioFile, setHasAudioFile] = useState(false);
  // 再生と文字起こしの連動（#110）。位置は AudioPlayer から受け取り、行の強調と自動追従に使う。
  const playerRef = useRef<AudioPlayerHandle>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [playMs, setPlayMs] = useState(0);
  const [playing, setPlaying] = useState(false);
  // 再生中は現在行を追いかけてスクロールする。利用者が自分でスクロールしたら追従をやめ、
  // 「再生位置に戻る」で再開する。
  const [following, setFollowing] = useState(true);
  // 自動追従のスクロール中はこの時刻まで。それ以外のスクロール（ホイール・スクロールバー・キー）は
  // 利用者の操作とみなして追従をやめる。
  const autoScrollUntil = useRef(0);
  // 文字起こし内検索（#111）。⌘F で開き、Enter / Shift+Enter で次 / 前へ。
  const [searchOpen, setSearchOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [matchPos, setMatchPos] = useState(0);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const q = query.trim().toLowerCase();
  const matches =
    searchOpen && q && detail
      ? detail.transcript.segments.filter((s) => s.text.toLowerCase().includes(q)).map((s) => s.idx)
      : [];
  const currentMatchIdx = matches.length ? matches[Math.min(matchPos, matches.length - 1)] : null;
  const moveMatch = (step: number) => {
    if (!matches.length) return;
    setFollowing(false);
    setMatchPos((p) => (Math.min(p, matches.length - 1) + step + matches.length) % matches.length);
  };
  const closeSearch = () => {
    setSearchOpen(false);
    setQuery("");
    setMatchPos(0);
  };
  useEffect(() => {
    if (currentMatchIdx == null) return;
    scrollRef.current
      ?.querySelector<HTMLElement>(`[data-seg-idx="${currentMatchIdx}"]`)
      ?.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [currentMatchIdx]);
  const seekToSegment = useCallback((seg: Segment) => {
    setFollowing(true);
    playerRef.current?.seek(seg.start_ms, true);
  }, []);
  // 議事録の「話の流れ」の時刻から再生する（Issue #392）。音声が無いか、録音の終わりより後なら押せない。
  // 関数を毎回作り直さない: 話題の行は今の話題が変わったときだけ描き直す（Issue #397）。
  const recDurationMs = detail?.recording.duration_ms;
  const seekMinutes = useCallback(
    (ms: number) =>
      audioSrc && recDurationMs !== undefined && ms <= recDurationMs
        ? () => {
            setFollowing(true);
            playerRef.current?.seek(ms, true);
          }
        : undefined,
    [audioSrc, recDurationMs],
  );
  // 議事録の話題の帯と今の話題の印（Issue #397）。音声が無ければ帯も印も出さない。
  const flowPlay = {
    durationMs: audioSrc ? (recDurationMs ?? null) : null,
    playMs: audioSrc && (playing || playMs > 0) ? playMs : null,
  };

  // 現在行が画面外に出たら中央へ寄せる（再生中かつ追従中だけ）。
  const followIdx =
    audioSrc && playing && following && detail
      ? segmentAt(detail.transcript.segments, playMs)
      : null;
  useEffect(() => {
    if (followIdx == null) return;
    const box = scrollRef.current;
    const row = box?.querySelector<HTMLElement>(`[data-seg-idx="${followIdx}"]`);
    if (!box || !row) return;
    const b = box.getBoundingClientRect();
    const r = row.getBoundingClientRect();
    if (r.top < b.top + 40 || r.bottom > b.bottom - 40) {
      autoScrollUntil.current = Date.now() + 800;
      row.scrollIntoView({ block: "center", behavior: "smooth" });
    }
  }, [followIdx]);

  // スペースキーで再生 / 一時停止。入力欄・ダイアログ・ふつうのボタンの中では奪わない
  // （ボタンはスペースで押すのが標準の操作）。ただし時刻ボタン（data-seek）に選択が残っているときは
  // 再生の切り替えにする。押したあと選択がそこに残るので、奪わないと同じ位置へ飛び直してしまう。
  // ←/→ は 15 秒戻る / 15 秒進む（再生バーのボタンと同じ）。⌘F は文字起こし内検索。
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (e.metaKey && !e.shiftKey && e.key.toLowerCase() === "f") {
        if (el?.closest("[role=dialog]")) return;
        e.preventDefault();
        setSearchOpen(true);
        setTab("transcript");
        requestAnimationFrame(() => searchInputRef.current?.select());
        return;
      }
      if (!audioSrc || e.metaKey || e.ctrlKey || e.altKey) return;
      const onSeekButton = !!el?.closest("[data-seek]");
      const typing = !!el?.closest("input, textarea, select, [contenteditable=true], [role=dialog]");
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        if (typing || el?.closest("[role=slider]")) return;
        e.preventDefault();
        playerRef.current?.skip(e.key === "ArrowLeft" ? -15000 : 15000);
        return;
      }
      if (e.code !== "Space") return;
      if (!onSeekButton && (typing || el?.closest("button, a"))) return;
      e.preventDefault();
      playerRef.current?.toggle();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [audioSrc]);


  const [tab, setTab] = useState<"minutes" | "transcript" | "translations">("transcript");
  // 会議の保存済みライブ文字起こし・ライブ翻訳（ADR-0048 / ADR-0037）。翻訳タブと、最終の文字起こしが
  // 無いときの仮表示に使う。
  const [liveRows, setLiveRows] = useState<SavedLiveCaption[] | null>(null);
  const [translationRows, setTranslationRows] = useState<SavedLiveTranslation[] | null>(null);
  // 保存したライブ文字起こし・翻訳が読めなかったとき（無いのと区別して文字起こしタブに出す）。
  const [liveLoadFailed, setLiveLoadFailed] = useState(false);
  const [translationLoadFailed, setTranslationLoadFailed] = useState(false);
  const [modalOpen, setModalOpen] = useState(false);
  // その場での作成・作り直し（ローカルのときだけ。確認ダイアログは出さない）。
  const [generating, setGenerating] = useState<string | null>(null);
  const [genProgress, setGenProgress] = useState<Progress | null>(null);
  // その場での作成が失敗したとき、議事録タブの中に残す（トーストはすぐ消えるため）。
  const [genError, setGenError] = useState<string | null>(null);
  // App は録音ごとに key={id} でこの画面を作り直すので、id は 1 つの画面の中で変わらない。
  // 作っている途中で離れて戻っても続きを見られるように、生成は inflightSummaries に持つ。
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    const close = markDetailOpen(id);
    // onCreated only calls setDetail, so the closure from this render stays correct.
    const stopRestored = onSummaryRestored(id, (summary) => onCreated(summary));
    return () => {
      alive.current = false;
      close();
      stopRestored();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  // 別の録音の生成の進捗（後から積んだ順番待ちなど）は映さない。
  useSummarizeProgress((p) => {
    if (p.recording_id === id) setGenProgress(p);
  });
  // 先に始めた生成が終わったら描き直す（順番待ちの表示を外すため）。
  const oldestInflight = useSyncExternalStore(subscribeInflight, () => isOldestInflight(id));
  const [presetTemplate, setPresetTemplate] = useState("minutes");
  const [askOpen, setAskOpen] = useState(false);
  const [confirmDel, setConfirmDel] = useState(false);
  const [deleting, setDeleting] = useState(false);
  // タイトルのインライン編集。
  const [editingTitle, setEditingTitle] = useState(false);
  const [titleValue, setTitleValue] = useState("");
  const [generatingTitle, setGeneratingTitle] = useState(false);
  const [confirmCloudTitle, setConfirmCloudTitle] = useState(false);
  const [savingTitle, setSavingTitle] = useState(false);

  // バックグラウンドジョブ（ADR-0024）。detail.active_job を起点に job://update で追う。
  const [job, setJob] = useState<Job | null>(null);
  const [jobProgress, setJobProgress] = useState<{ done: number; total: number | null }>({
    done: 0,
    total: null,
  });
  // 後から文字起こしするときの話者分離もホームと同じ設定を使う（既定 ON・#115）。
  const [transcribeDiarize, setTranscribeDiarizeState] = useState(getDiarizePref);
  const setTranscribeDiarize = (on: boolean) => {
    setTranscribeDiarizeState(on);
    setDiarizePref(on);
  };
  const [canceling, setCanceling] = useState(false);
  const [confirmCancel, setConfirmCancel] = useState(false);
  const [starting, setStarting] = useState(false);
  const processing = job?.status === "pending" || job?.status === "running";
  // このジョブの失敗はこの画面で出す（App のトーストと二重にしない）。
  useEffect(() => {
    setShownJob(job?.id ?? null);
    return () => setShownJob(null);
  }, [job?.id]);
  const jobFailed = job?.status === "failed";
  // 実処理中（順番待ち=pending/queued を除く）だけ「ローディングが進んでいる」実感のため
  // 経過時間を刻む。core は多くの段で incremental % を出さない（stage,0,None のみ）ので、
  // 経過時間が「止まっていない」ことの唯一の可視シグナルになる（ETA/% は別途）。
  const jobActive = job?.status === "running" && job.stage !== "queued";
  // 実処理中は 1 秒ごとに now を刻み、経過時間と ETA（残り約N分）を導出する。now を state に
  // 持つことで、経過は jobClock の起点から、ETA はステージ実進捗アンカーから、同じ now で一貫して
  // 計算できる（起点は jobClock 側に持つので画面遷移で remount してもリセットしない）。
  const [nowMs, setNowMs] = useState(0);

  // 指定テンプレへ preset してモーダルを開く（AIで作成グループ / 再生成 / 空状態 共通）。
  const openModal = (templateId: string) => {
    // A summary sends the transcript and speakers the view holds now; while a job is
    // rewriting them (Issue #102) the result would describe the old speakers.
    // 直している行がある間は、保存前の本文で作らない（Issue #320）。
    if (processing || editingIdx !== null) return;
    setPresetTemplate(templateId);
    setModalOpen(true);
  };

  // 議事録・要約を作る／作り直す。ローカルならその場で始めて見出しの横に進み具合を出す
  // （作り直しても前の内容は残るので確認しない）。クラウドは文字起こしを外へ送るので、
  // 送信先を見せて押してもらうダイアログ（TemplateModal）に回す。
  // 設定を読む間に 2 回押されても 2 回作らないよう、押した時点で同期的に止める。
  const startingSummary = useRef(false);
  const makeSummary = async (templateId: string) => {
    if (processing || generating || editingIdx !== null || startingSummary.current || !detail) return;
    startingSummary.current = true;
    setGenerating(templateId);
    let engine: Settings["engine"] = "cloud";
    try {
      engine = (await getSettings()).engine;
    } catch {
      // 読めないときはクラウド扱い（黙って送らない）。
    }
    startingSummary.current = false;
    // やめる was pressed while the settings were read: nothing has started yet, so do not start.
    if (stopBeforeStart.current) {
      stopBeforeStart.current = false;
      setGenerating(null);
      return;
    }
    if (engine !== "local") {
      setGenerating(null);
      openModal(templateId);
      return;
    }
    const label = templateLabel(templateId);
    const replacing = !!findSummary(detail.summaries, templateId);
    const run = summarize(detail.transcript, id, templateId);
    follow(startSummary(id, templateId, run));
    const forId = id;
    run.then(
      (saved) => {
        const message = replacing ? t.detail.page.redone(label) : t.detail.page.created(label);
        // 作り直しはしばらく「元に戻す」で前の版に戻せる（Issue #223）。
        // 別の画面にいるときは「開く」で戻れるようにする。
        if (isDetailOpen(forId))
          toast(
            message,
            "success",
            replacing ? { label: t.detail.page.undo, onClick: () => void undoRedo(forId, templateId, saved.summary_id, label) } : undefined,
          );
        else toast(message, "success", { label: t.job.open, onClick: () => navigate({ view: "detail", id: forId }) });
      },
      // 「やめる」で止めたときは何も出さない（前の内容がそのまま残る）。
      (e) => {
        if (!isSummarizeCancelled(e)) toast(translateError(e, t), "error");
      },
    );
  };

  // 作り直しを元に戻す。いま開いている詳細画面（作り直しを始めた後に開き直した画面も）へ前の版を
  // 映す。開いていなければ、次に開いたときに DB から読み直される。
  // 消すのはこの通知の版（summaryId）だけ。後でまた作り直されていれば何も消さない（Issue #287）。
  // None は録音が消えた・前の版が無い場合も返るので、通知は理由を言わない。
  const undoRedo = async (forId: string, templateId: string, summaryId: number, label: string) => {
    try {
      const previous = await restorePreviousSummary(forId, templateId, summaryId);
      if (!previous) {
        toast(t.detail.page.notUndone(label), "info");
        return;
      }
      summaryRestored(forId, previous);
      toast(t.detail.page.undone(label), "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    }
  };

  // 作っている途中の議事録・要約をやめる（ローカルのとき。Issue #223）。
  const stopBeforeStart = useRef(false);
  const stopSummary = () => {
    if (startingSummary.current) stopBeforeStart.current = true;
    else void cancelSummarize(id).catch(() => {});
  };

  // 作っている途中の生成を、この画面に映す（作り始めたときと、途中で戻ってきたとき）。
  const follow = (entry: InflightSummary) => {
    setGenerating(entry.templateId);
    setGenProgress(null);
    setGenError(null);
    entry.run
      .then((summary) => {
        if (alive.current) onCreated(summary);
      })
      .catch((e) => {
        if (alive.current && !isSummarizeCancelled(e)) setGenError(translateError(e, t));
      })
      .finally(() => {
        if (!alive.current) return;
        setGenerating(null);
        setGenProgress(null);
      });
  };

  // 発言単位の話者訂正（Issue #19）。チップを押すと、その発言だけ話者を選び直せる。
  // 改名（onRenamed）がクラスタ全体を変えるのに対し、こちらは 1 行だけを動かす。
  const [fixingSeg, setFixingSeg] = useState<Segment | null>(null);
  // 小さなメニューを出す位置（本文の列の中の座標）。押した行の話者チップの真下。
  const [fixAt, setFixAt] = useState<{ top: number; left: number } | null>(null);
  // 本文を直している発言の idx（Issue #308）。開けるのは 1 行だけ。
  // 打った文字と保存中かどうかもここで持つ。文字起こしタブを離れると入力欄は消えるので（Issue #320）。
  const [lineEdit, setLineEdit] = useState<{ idx: number; draft: string; saving: boolean } | null>(null);
  const editingIdx = lineEdit?.idx ?? null;
  const lineEditing = lineEdit !== null;
  // 処理・要約が別の道（ほかの画面など）から始まると入力欄は閉じるので、開いていた行も忘れる。
  // 残すと、終わったあとに古い本文のまま入力欄が戻ってくる（Issue #320）。
  useEffect(() => {
    if (processing || generating) setLineEdit(null);
  }, [processing, generating]);
  const openLine = useCallback(
    (seg: Segment | null) => setLineEdit(seg ? { idx: seg.idx, draft: seg.text, saving: false } : null),
    [],
  );
  const setLineDraft = useCallback((draft: string) => setLineEdit((cur) => cur && { ...cur, draft }), []);
  const contentRef = useRef<HTMLDivElement>(null);
  const fixRef = useRef<HTMLDivElement>(null);
  const openFix = useCallback((seg: Segment) => {
    const box = contentRef.current;
    const chip = box
      ?.querySelector<HTMLElement>(`[data-seg-idx="${seg.idx}"]`)
      ?.querySelector<HTMLElement>("button:not([data-seek])");
    if (!box || !chip) return;
    const b = box.getBoundingClientRect();
    const c = chip.getBoundingClientRect();
    setFixAt({ top: c.bottom - b.top + 4, left: c.left - b.left });
    setFixingSeg(seg);
  }, []);
  useEffect(() => {
    if (!fixingSeg) return;
    const onDown = (e: MouseEvent) => {
      if (fixRef.current && !fixRef.current.contains(e.target as Node)) setFixingSeg(null);
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setFixingSeg(null);
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [fixingSeg]);

  // 本文/話者/音声を取り直す（ジョブ完了後の反映用。UI 状態＝タブ等はリセットしない）。
  const reloadDetail = useCallback(() => {
    // 訂正モーダルは押した瞬間の Segment を掴んでいる。再取得で segments が
    // 総入れ替えになると（再文字起こし等）、旧発言の本文を表示したまま新しい idx の
    // 別発言へ書き込む経路ができる。再話者分離では本文も idx も変わらないが、選べる話者が
    // 変わるので、どちらの場合もここで捨てる。
    setFixingSeg(null);
    setLineEdit(null);
    getRecording(id)
      .then((d) => {
        if (d) {
          setDetail(d);
          setJob(d.active_job ?? null);
        }
      })
      .catch(() => {
        /* 再取得失敗は無視（既存表示を保つ） */
      });
    recordingAudioSrc(id)
      .then(setAudioSrc)
      .catch(() => {});
  }, [id]);

  // マウント時の取りこぼし対策（advisor）: 詳細取得〜job://update 購読の隙間に、fast-fail
  // （no_audio / no_transcript 等）の failed が飛ぶと「処理中」で固まる。active_job を
  // 抱えたら一度だけ listJobs で突き合わせて決着を取り直す。
  const reconcileActiveJob = useCallback(
    (jobId: string) => {
      listJobs()
        .then((jobs) => {
          const mine = jobs.find((j) => j.id === jobId);
          // 一覧（pending/running/failed）に居なければ done/canceled で決着済み → 取り直す。
          if (!mine) reloadDetail();
          else setJob(mine);
        })
        .catch(() => {});
    },
    [reloadDetail],
  );

  // job://update 購読。**自分（recording_id===id）宛のみ**反映する（要石: 相関付け）。
  // 完了/失敗トースト・サイドバー更新は App が担うので、ここは自分のビュー更新だけに徹する。
  useJobUpdate((u) => {
    if (u.recording_id !== id) return;
    // タイトル自動生成（Issue #4）は画面の処理中表示に関わらない。付いたら名前だけ取り直す。
    if (u.kind === TITLE_JOB_KIND) {
      if (u.status === "done") {
        getRecording(id)
          .then((d) =>
            setDetail((cur) => (cur && d ? { ...cur, recording: { ...cur.recording, title: d.recording.title } } : cur)),
          )
          .catch(() => {});
      }
      return;
    }
    // 文字起こしの翻訳（ADR-0062）は useTranscriptTranslation が扱う。
    if (u.kind === TRANSLATE_JOB_KIND) return;
    // 中断を頼んだ直後に処理が終わる・失敗することもある。どの終わり方でも「中断しています…」を外す。
    if (u.status === "done" || u.status === "failed" || u.status === "canceled") setCanceling(false);
    if (u.status === "done") {
      setJob(null);
      setJobProgress({ done: 0, total: null });
      reloadDetail();
    } else if (u.status === "canceled") {
      setJob(null);
      setCanceling(false);
      setJobProgress({ done: 0, total: null });
    } else if (u.status === "failed") {
      setJob((prev) => (prev ? { ...prev, status: "failed", error: u.error } : prev));
    } else {
      // pending / running。stage/進捗を反映（prev が無ければイベントから合成）。
      setJob((prev) => ({
        id: u.job_id,
        recording_id: u.recording_id,
        kind: u.kind,
        status: u.status,
        params: prev?.params ?? { diarize: false, stt_lang: null, transcription_model: "", lang },
        stage: u.stage ?? prev?.stage ?? null,
        error: null,
        created_at: prev?.created_at ?? "",
        updated_at: prev?.updated_at ?? "",
      }));
      setJobProgress({ done: u.done, total: u.total });
    }
  });

  // 経過/ETA タイマー: 1 秒ごとに now を更新するだけ（起点は jobClock が保持）。
  useEffect(() => {
    if (!jobActive || !job) {
      setNowMs(0);
      return;
    }
    markJobStart(job.id); // App 未観測でも自分で種を蒔く（冪等）
    const tick = () => setNowMs(Date.now());
    tick();
    const h = window.setInterval(tick, 1000);
    return () => window.clearInterval(h);
  }, [jobActive, job?.id, job?.stage]);

  // now を起点/アンカーと突き合わせて経過と ETA を導出（render で毎秒再計算）。
  const jobStart = jobActive && job ? getJobStart(job.id) : undefined;
  const elapsedSec = jobStart && nowMs ? Math.max(0, Math.floor((nowMs - jobStart) / 1000)) : 0;
  // ETA は total 付き進捗（＝単一ファイル文字起こしの whisper 0-100%）でのみ出す。会議/話者分離は
  // total が来ない（core が %を出さない）ので自動的に経過時間だけになる。ステージ実進捗アンカーから
  // 線形外挿し、pct が十分に進んで(>5%)かつ未完了のときだけ表示（序盤の暴れと 100% 近傍の 0 を避ける）。
  const pctFrac = jobProgress.total ? jobProgress.done / jobProgress.total : 0;
  const stageStart = jobActive && job?.stage ? getStageStart(job.id, job.stage) : undefined;
  const etaMin =
    stageStart && nowMs && pctFrac > 0.05 && pctFrac < 1
      ? Math.max(1, Math.ceil((((nowMs - stageStart) / 1000) * (1 - pctFrac)) / pctFrac / 60))
      : null;

  // 文字起こしジョブ投入（空 transcript の録音・再文字起こし）。
  const startTranscribe = async () => {
    if (starting || processing || lineEditing) return;
    setStarting(true);
    try {
      const res = await transcribeRecording(id, transcribeDiarize);
      // transcribe_recording は必ずジョブを積む（job_id は非 null）が、型上 optional なので楽観 seed は
      // job_id があるときだけ（無ければ即続く job://update が本物の id で state を埋める）。
      if (res.job_id) {
        setJob({
          id: res.job_id,
          recording_id: id,
          kind: "transcribe",
          status: "pending",
          params: { diarize: transcribeDiarize, stt_lang: null, transcription_model: "", lang },
          stage: null,
          error: null,
          created_at: "",
          updated_at: "",
        });
        setJobProgress({ done: 0, total: null });
      }
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setStarting(false);
    }
  };

  // 後付け話者分離ジョブ投入（話者未割当の File/Mic、またはやり直し。Issue #102）。
  const startDiarize = async () => {
    if (starting || processing || generating || lineEditing || startingSummary.current) return;
    setStarting(true);
    try {
      const res = await diarizeRecording(id);
      if (res.job_id) {
        setJob({
          id: res.job_id,
          recording_id: id,
          kind: "diarize",
          status: "pending",
          params: { diarize: false, stt_lang: null, transcription_model: "", lang },
          stage: null,
          error: null,
          created_at: "",
          updated_at: "",
        });
        setJobProgress({ done: 0, total: null });
      }
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setStarting(false);
    }
  };

  // 順番待ち（pending）のジョブをキャンセル（running は完走）。
  // 実行中の中断（#114）。順番待ちはその場で消え、実行中は処理が止まった時点で
  // job://update（canceled）が届く。それまでは「中断しています…」を出す。
  const onCancelJob = async () => {
    setConfirmCancel(false);
    if (!job) return;
    const running = job.status === "running";
    try {
      const ok = await cancelJob(job.id);
      if (ok && running) {
        setCanceling(true);
      } else if (ok) {
        setJob(null);
        setJobProgress({ done: 0, total: null });
        refreshRecents();
      }
    } catch (e) {
      toast(translateError(e, t), "error");
    }
  };

  // stage キー → 表示名（job.stages。未知キーは transcribe へフォールバック）。
  const stageLabel = (stage: string | null): string =>
    (stage && t.job.stages[stage]) || t.job.stages.transcribe;

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    setTab("transcript");
    setModalOpen(false);
    setGenerating(null);
    setGenProgress(null);
    setAskOpen(false);
    setConfirmDel(false);
    setEditingTitle(false);
    // 訂正モーダルも必ず捨てる。残すと「別録音へ遷移したのにモーダルだけ前の録音の
    // 発言を掴んでいる」状態になり、選んだ瞬間に**別録音の無関係な発言**が書き換わる
    // （話者候補は新録音のものなので、コア側の話者検証も素通りしてしまう）。
    setFixingSeg(null);
    setLineEdit(null);
    setAudioSrc(null);
    setHasAudioFile(false);
    setJob(null);
    setJobProgress({ done: 0, total: null });
    // 画面の中の選択だけ戻す。設定の既定（setDiarizePref）は書き換えない。
    setTranscribeDiarizeState(getDiarizePref());
    // 再生用の音声 URL（無くても本体表示は止めない・best-effort）。
    recordingAudioSrc(id)
      .then((src) => {
        if (!cancelled) setAudioSrc(src);
      })
      .catch(() => {
        /* 音声が無くても致命的でない */
      });
    recordingAudioExports(id)
      .then((a) => {
        if (!cancelled) setHasAudioFile(a.kinds.length > 0 || a.notWav);
      })
      .catch(() => {});
    getRecording(id)
      .then((d) => {
        if (cancelled) return;
        if (!d) {
          navigate({ view: "history" });
          return;
        }
        setDetail(d);
        // 議事録・要約があれば議事録タブから、無ければ文字起こしタブから見せる。
        // 作っている途中で戻ってきたときも、進み具合が出る議事録タブから見せる。
        setTab(d.summaries.length > 0 || inflightSummary(id) ? "minutes" : "transcript");
        setLoading(false);
        // 処理中で開く（active_job）。取りこぼし対策で一度だけ突き合わせる。
        if (d.active_job) {
          setJob(d.active_job);
          reconcileActiveJob(d.active_job.id);
        }
      })
      .catch((e) => {
        if (cancelled) return;
        // 原文（キー）のまま保持し、表示時に translateError する（言語切替にも追従させる）。
        setError(String(e));
        setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [id, navigate, reconcileActiveJob]);

  // 会議だけ、保存したライブ文字起こし・翻訳を読む（無くても本体表示は止めない・best-effort）。
  const isLive = detail?.recording.id === id && isMeetingSource(detail.recording.source_type);
  useEffect(() => {
    setLiveRows(null);
    setTranslationRows(null);
    setLiveLoadFailed(false);
    setTranslationLoadFailed(false);
    if (!isLive) return;
    let active = true;
    listLiveCaptions(id)
      .then((rows) => active && setLiveRows(rows))
      .catch(() => active && setLiveLoadFailed(true));
    listLiveTranslations(id)
      .then((rows) => active && setTranslationRows(rows))
      .catch(() => active && setTranslationLoadFailed(true));
    return () => {
      active = false;
    };
  }, [id, isLive]);

  // 同じテンプレの要約は置換（upsert）。重複カードを増やさない。
  // 前に作り始めた生成がまだ続いていれば、戻ってきたこの画面にも出す。
  // （上の id effect が generating を空にしたあとに走るよう、ここに置く。）
  useEffect(() => {
    const entry = inflightSummary(id);
    if (entry) follow(entry);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- 開いたときに 1 回だけ見る
  }, [id]);

  const onCreated = (summary: Summary) =>
    setDetail((prev) => {
      if (!prev) return prev;
      const idx = prev.summaries.findIndex((s) => s.template_id === summary.template_id);
      const summaries =
        idx >= 0
          ? prev.summaries.map((s, i) => (i === idx ? summary : s))
          : [...prev.summaries, summary];
      return { ...prev, summaries };
    });

  const fixSegmentSpeaker = async (segIdx: number, speakerId: string | null) => {
    // detail が prop の id に追いついていない窓（遷移直後）を弾く。
    //
    // ⚠️ **これは id 変更 effect の setFixingSeg(null) の二重化ではない。** 別録音へ遷移すると
    // detail も id も新録音になるので、この条件は成立してしまう。「モーダルが前の録音の発言を
    // 掴んだまま残る」を止めているのは effect 側のリセットだけで、そちらを消すと防御はゼロ。
    // 本当に二重化するなら fixingSeg に録音 id を同梱して比べる必要がある。
    // 選んだ時点でモーダルは必ず閉じる（成否・分岐によらず）。
    setFixingSeg(null);
    if (!detail || detail.recording.id !== id) {
      // 起きないはずの分岐。黙って return すると「二重防御が効いた」のか「壊れた」のか
      // 区別できないので、必ず痕跡を残す。
      console.warn("[mojiroku] 訂正の対象録音が一致しないため中止", {
        expected: id,
        got: detail?.recording.id,
      });
      return;
    }
    let changed: boolean;
    let removed: string | null;
    try {
      // changed は「実際に変えたか」。同じ話者を選び直したときは false。
      // ここを見ずに stale を撒くと、DB は無変更なのに画面だけ「要約が古い」になり、
      // 7B モデルでの作り直し（分単位）を無駄に促してしまう。
      ({ changed, removed_speaker_id: removed } = await setSegmentSpeaker(id, segIdx, speakerId));
    } catch (e) {
      toast(translateError(e, t), "error");
      return;
    }
    if (!changed) {
      // 同じ話者を選び直した場合。コア側が何も変えていないので、こちらも
      // 要約の stale を撒かない（撒くと 7B 要約の作り直しを無駄に促す）。
      // 「押したのに無反応」に見えないよう、変化が無かったことは伝える。
      toast(t.composite.speakerUnchanged, "info");
      return;
    }
    // 再取得せずローカル state をパッチする（改名・タイトル変更と同じ作法）。
    // await の間に別録音へ遷移していることがあるので、prev 側でも id を確かめる
    // （DB は prop の id で書いているので誤書き込みは起きないが、画面だけズレる）。
    setDetail((prev) =>
      prev && prev.recording.id === id
        ? {
            ...prev,
            // 発言ゼロになった「別の人にする」の話者はコアが消したので、チップも外す（Issue #260）。
            speakers: removed ? (prev.speakers ?? []).filter((x) => x.id !== removed) : prev.speakers,
            transcript: {
              ...prev.transcript,
              segments: prev.transcript.segments.map((x) =>
                x.idx === segIdx ? { ...x, speaker_id: speakerId } : x,
              ),
            },
            // 要約はコア側で stale が立つので、こちらでも印を合わせる。
            summaries: prev.summaries.map((x) => ({ ...x, stale: true })),
          }
        : prev,
    );
    toast(t.composite.speakerFixed, "success");
  };

  // 「別の人にする」（Issue #226）。コアが新しい話者を作って発言を移し、要約を stale にする。
  // 戻ってきた話者を無名のチップとして足す（名前は他の話者と同じくチップから付けられる）。
  const fixSegmentToNewSpeaker = async (segIdx: number) => {
    setFixingSeg(null);
    if (!detail || detail.recording.id !== id) return;
    let created: Speaker;
    try {
      created = await setSegmentNewSpeaker(id, segIdx);
    } catch (e) {
      toast(translateError(e, t), "error");
      return;
    }
    setDetail((prev) =>
      prev && prev.recording.id === id
        ? {
            ...prev,
            speakers: [...(prev.speakers ?? []), created],
            transcript: {
              ...prev.transcript,
              segments: prev.transcript.segments.map((x) =>
                x.idx === segIdx ? { ...x, speaker_id: created.id } : x,
              ),
            },
            summaries: prev.summaries.map((x) => ({ ...x, stale: true })),
          }
        : prev,
    );
    toast(t.composite.speakerFixed, "success");
  };

  // 発言の本文を直す（Issue #308）。行は memo なので、再生中に毎回作り直さないよう useCallback にする。
  // 失敗したら入力欄は打った文字のまま残す（lineEdit を閉じない）。
  const saveSegmentText = useCallback(
    async (seg: Segment, text: string) => {
      const mark = (saving: boolean) => setLineEdit((cur) => (cur?.idx === seg.idx ? { ...cur, saving } : cur));
      mark(true);
      let changed: boolean;
      try {
        changed = await updateSegmentText(id, seg.idx, text);
      } catch (e) {
        mark(false);
        toast(translateError(e, t), "error");
        return;
      }
      setLineEdit((cur) => (cur?.idx === seg.idx ? null : cur));
      // 同じ本文ならコアは何も変えていないので、要約の stale も撒かない（fixSegmentSpeaker と同じ）。
      if (!changed) return;
      const saved = normalizeSegmentText(text);
      // await の間に別録音へ遷移していることがあるので、prev 側で id を確かめる。
      setDetail((prev) =>
        prev && prev.recording.id === id
          ? {
              ...prev,
              transcript: {
                ...prev.transcript,
                segments: prev.transcript.segments.map((x) => (x.idx === seg.idx ? { ...x, text: saved } : x)),
              },
              summaries: prev.summaries.map((x) => ({ ...x, stale: true })),
            }
          : prev,
      );
    },
    [id, t, toast],
  );

  // やることを済み/未完了にする（Issue #336）。先に画面を変え、断られたら戻す。
  // 本文も比べるので、待つ間に議事録が作り直されていれば別のやることには付けない。
  // 保存を待つ間はその行を押せなくする。遅れて断られた保存が、後の操作を戻さないように。
  // 作り直している議事録の行も、やり直しのボタンと同じく押せなくする。
  const todoKey = (templateId: string, index: number) => `${id}\n${templateId}\n${index}`;
  const toggleActionItem = async (templateId: string, index: number, item: ActionItem, done: boolean) => {
    const key = todoKey(templateId, index);
    if (pendingTodos.has(key)) return;
    setPendingTodos((prev) => new Set(prev).add(key));
    const mark = (value: boolean) =>
      setDetail((prev) =>
        prev && prev.recording.id === id
          ? {
              ...prev,
              summaries: prev.summaries.map((s) =>
                s.template_id !== templateId
                  ? s
                  : {
                      ...s,
                      action_items: s.action_items.map((a, i) =>
                        i === index && a.text === item.text ? { ...a, done: value } : a,
                      ),
                    },
              ),
            }
          : prev,
      );
    mark(done);
    try {
      await setActionItemDone(id, templateId, index, item.text, done);
    } catch (e) {
      mark(!done);
      toast(translateError(e, t), "error");
    } finally {
      setPendingTodos((prev) => {
        const next = new Set(prev);
        next.delete(key);
        return next;
      });
    }
  };

  const onRenamed = (speakerId: string, displayName: string | null) =>
    setDetail((prev) =>
      prev
        ? {
            ...prev,
            speakers: prev.speakers?.map((s) =>
              s.id === speakerId ? { ...s, display_name: displayName } : s,
            ),
          }
        : prev,
    );

  // 削除（取り消し不可 → 確認後）。成功したら履歴へ戻り、サイドバー最近も更新。
  const onDelete = async () => {
    setDeleting(true);
    try {
      await deleteRecording(id);
      refreshRecents();
      toast(t.history.deleted, "success");
      navigate({ view: "history" });
    } catch (e) {
      toast(translateError(e, t), "error");
      setDeleting(false);
    }
  };

  // タイトル編集開始（現在の生タイトルを初期値に）。
  const beginEditTitle = () => {
    if (generatingTitle) return; // 生成結果と手入力がぶつからないように
    setTitleValue(detail?.recording.title ?? "");
    setEditingTitle(true);
  };

  // 文字起こしからタイトルを生成（Issue #4）。クラウド設定なら送信前に確認する。
  const requestGenerateTitle = async () => {
    if (generatingTitle) return;
    let engine: string = "cloud";
    try {
      engine = (await getSettings()).engine;
    } catch {
      // 読めないときはクラウド扱い（確認を出す）。
    }
    if (engine === "cloud") setConfirmCloudTitle(true);
    else void runGenerateTitle();
  };
  const runGenerateTitle = async () => {
    setConfirmCloudTitle(false);
    setGeneratingTitle(true);
    try {
      const next = await generateTitle(id);
      setDetail((d) => (d ? { ...d, recording: { ...d.recording, title: next } } : d));
      refreshRecents();
      toast(t.history.titleGenerated, "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setGeneratingTitle(false);
    }
  };

  // タイトル保存（null/空白で既定の「無題」へ）。成功したら表示とサイドバー最近を更新。
  const saveTitle = async () => {
    if (savingTitle) return;
    setSavingTitle(true);
    try {
      await renameRecording(id, titleValue);
      const next = titleValue.trim() || null;
      setDetail((d) => (d ? { ...d, recording: { ...d.recording, title: next } } : d));
      setEditingTitle(false);
      refreshRecents();
      toast(t.history.renamed, "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setSavingTitle(false);
    }
  };

  if (loading) {
    return (
      <div className="flex min-h-full items-center justify-center">
        <Spinner size={22} />
      </div>
    );
  }

  if (error || !detail) {
    return (
      <div className="flex min-h-full flex-col items-center justify-center gap-3 px-8 text-center">
        <div className="text-[14px] text-sub">{t.detail.loadFailed}</div>
        {error && (
          <div className="max-w-md text-[12px] text-muted">{translateError(error, t)}</div>
        )}
        <button
          onClick={() => navigate({ view: "history" })}
          className="mt-1 text-[13px] text-brand-light hover:text-brand-lighter"
        >
          {t.detail.backToHistory}
        </button>
      </div>
    );
  }

  const rec = detail.recording;
  const title = recordingTitle(rec, lang);
  const speakers = detail.speakers ?? [];
  const hasTranscript = detail.transcript.segments.length > 0;
  // 再生中の行（二分探索なので毎回求めてよい）。一度も再生していない間は強調しない。
  const activeIdx =
    audioSrc && (playing || playMs > 0) ? segmentAt(detail.transcript.segments, playMs) : null;
  // 要約・議事録は文字起こしがあって処理中でないときだけ作れる（#107）。
  const canSummarize = hasTranscript && !processing;
  // 後付けアクションの可否（ADR-0024）。処理中は隠す。会議は録音時に話者付与済み＝diarize 不可。
  const canTranscribe = !processing && !hasTranscript;
  const canDiarize =
    !processing && hasTranscript && speakers.length === 0 && !isMeetingSource(rec.source_type);
  // Existing speakers can be re-analysed, including meetings (remote track only; Issue #102).
  // A meeting with no speaker rows (its earlier run found no remote turns) can also retry.
  const canRediarize =
    !processing && hasTranscript && (speakers.length > 0 || isMeetingSource(rec.source_type));
  const queued = !!job && (job.status === "pending" || job.stage === "queued");
  const jobKind = job?.kind === "diarize" ? "diarize" : "transcribe";
  const pct = jobProgress.total
    ? Math.min(100, Math.round((jobProgress.done / jobProgress.total) * 100))
    : null;
  // 進み具合の細かい行（段・%・経過・残り）。処理が止まっていないことを見せる唯一の手がかり。
  const jobDetail = [
    queued ? null : stageLabel(job?.stage ?? null),
    pct != null ? `${pct}%` : null,
    jobActive ? `${t.job.elapsed} ${formatDuration(elapsedSec * 1000)}` : null,
    etaMin != null ? t.job.remaining(etaMin) : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const page = t.detail.page;
  // 作成中の一言（順番待ち・モデルのダウンロード中・生成中）。
  const genLabel = (doing: string) => {
    const tm = t.detail.templateModal;
    // 先に始めた別の録音の生成があるうちは順番待ちと出す（順番待ちの通知より後に開いた画面にも出るように）。
    if (!oldestInflight) return tm.progressQueued;
    if (genProgress?.stage === "queued") return tm.progressQueued;
    if (genProgress?.stage === "download_llm" && genProgress.total)
      return tm.progressDownload(Math.round((genProgress.done / genProgress.total) * 100));
    return doing;
  };
  const summaries = detail.summaries;
  // 議事録タブに並べる順（要約 → 議事録 → やること → それ以外）。
  const ORDER = ["summary", "minutes", "action_items"];
  const sections = [...summaries].sort(
    (x, y) =>
      (ORDER.indexOf(x.template_id) + 1 || 99) - (ORDER.indexOf(y.template_id) + 1 || 99),
  );
  const hasMinutes = !!findSummary(summaries, "minutes");
  // まだ要約の無い自分のテンプレートと、いまそのどれかから作っている途中か（Issue #324）。
  const freeCustoms = (customTemplates ?? []).filter((c) => !findSummary(summaries, c.id));
  const newCustom = generating && !isBuiltin(generating) && !findSummary(summaries, generating) ? generating : null;
  const showTranslations = !!translationRows?.length;
  const draftRows = !hasTranscript && liveRows?.length ? liveRows : null;
  const stopJob = () => (job?.status === "pending" ? void onCancelJob() : setConfirmCancel(true));
  const listenTo = (speakerId: string) => {
    const seg = detail.transcript.segments.find((x) => x.speaker_id === speakerId);
    if (seg) seekToSegment(seg);
  };

  const moreItems: MoreMenuItem[] = [
    { label: t.history.rename, onSelect: beginEditTitle, disabled: generatingTitle },
    ...(hasTranscript && !processing
      ? [{ label: t.history.generateTitle, onSelect: () => void requestGenerateTitle(), disabled: generatingTitle }]
      : []),
    // 作っている議事録は今の話者で書かれるので、その間は話者を変える操作を止める。
    ...(canRediarize
      ? [
          {
            label: page.rediarize,
            onSelect: () => void startDiarize(),
            disabled: starting || generating !== null || lineEditing,
            title: lineEditing ? t.detail.finishLineEdit : undefined,
          },
        ]
      : []),
    { label: t.common.delete, onSelect: () => setConfirmDel(true), danger: true },
  ];

  // 処理中・順番待ち・失敗を、本文の代わりに真ん中へ出す（文字起こしがまだ無いとき）。
  const jobState = processing ? (
    <div role="status" className="flex flex-col items-center gap-2 py-16 text-center">
      {queued ? <ClockIcon size={22} className="text-muted" /> : <Spinner size={22} />}
      <div className="mt-1 text-[15px] font-semibold text-ink">
        {queued ? page.queuedTitle : page.working[jobKind]}
      </div>
      {queued && <div className="text-[12px] text-muted">{page.queuedHint}</div>}
      {jobDetail && <div className="font-mono text-[11px] text-dim tnum">{jobDetail}</div>}
      {pct != null && (
        <div className="mt-1 h-1 w-48 overflow-hidden rounded-full bg-border-2">
          <div className="h-full rounded-full bg-brand transition-[width]" style={{ width: `${pct}%` }} />
        </div>
      )}
      <button
        onClick={stopJob}
        disabled={canceling}
        className="mt-1 text-[12px] text-sub underline underline-offset-4 transition-colors hover:text-ink disabled:opacity-60"
      >
        {canceling ? t.job.canceling : page.stop}
      </button>
    </div>
  ) : jobFailed && job ? (
    <div role="alert" className="flex flex-col items-center gap-2 py-16 text-center">
      <AlertIcon size={22} className="text-red-light" />
      <div className="mt-1 text-[15px] font-semibold text-ink">{page.failed[jobKind]}</div>
      <div className="max-w-md text-[12px] text-muted">
        {job.error ? translateError(job.error, t) : t.job.failedToast}
      </div>
      <button
        onClick={() => void (job.kind === "diarize" ? startDiarize() : startTranscribe())}
        disabled={starting}
        className="mt-2 h-8 rounded-ctl border border-border-3 px-4 text-[12px] font-medium text-body transition-colors hover:bg-hover disabled:opacity-50"
      >
        {page.retry}
      </button>
    </div>
  ) : null;

  const transcribeButton = (
    <button
      onClick={() => void startTranscribe()}
      disabled={starting}
      className="inline-flex h-9 items-center justify-center gap-1.5 rounded-ctl bg-brand px-4 text-[13px] font-semibold text-on-brand transition-[filter] hover:brightness-110 disabled:opacity-50"
    >
      {starting && <Spinner size={13} />}
      {page.transcribe}
    </button>
  );

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="shrink-0 border-b border-line">
        <div className="mx-auto w-full max-w-[720px] px-6 pb-3 pt-[18px]">
          <div className="flex items-start justify-between gap-4">
            <div className="min-w-0 flex-1">
              {editingTitle ? (
                <div className="flex items-center gap-2">
                  <input
                    autoFocus
                    value={titleValue}
                    onChange={(e) => setTitleValue(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void saveTitle();
                      } else if (e.key === "Escape") {
                        e.preventDefault();
                        setEditingTitle(false);
                      }
                    }}
                    aria-label={t.history.renameTitle}
                    placeholder={recordingTitle({ ...rec, title: null }, lang)}
                    className="min-w-0 flex-1 rounded-tag border border-brand bg-surface px-2 py-0.5 text-[18px] font-bold text-ink ring-2 ring-brand/25"
                    style={{ outline: "none" }}
                  />
                  <button
                    onClick={() => void saveTitle()}
                    disabled={savingTitle}
                    aria-label={t.common.save}
                    title={t.common.save}
                    className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-brand text-on-brand transition-[filter] hover:brightness-110 disabled:opacity-50"
                  >
                    {savingTitle ? <Spinner size={13} /> : <CheckIcon size={14} />}
                  </button>
                  <button
                    onClick={() => setEditingTitle(false)}
                    disabled={savingTitle}
                    aria-label={t.common.cancel}
                    title={t.common.cancel}
                    className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-dim transition-colors hover:bg-surface-2 hover:text-body disabled:opacity-50"
                  >
                    <XIcon size={14} />
                  </button>
                </div>
              ) : (
                <h1 className="flex items-center gap-2 truncate text-[18px] font-bold text-ink">
                  <span className="truncate">{title}</span>
                  {generatingTitle && <Spinner size={14} />}
                </h1>
              )}
              <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-2 text-[12px] text-sub">
                <span className="shrink-0">
                  {formatDateWeekday(rec.created_at, lang)} {formatClockTime(rec.created_at, lang)}
                </span>
                <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-border-2 bg-surface-2 px-2 py-0.5 text-[11px] text-sub tnum">
                  <ClockIcon size={11} />
                  {formatDurationHuman(rec.duration_ms, lang)}
                </span>
                {speakers.length > 0 && (
                  <>
                    <span className="h-3.5 w-px shrink-0 bg-border-3" aria-hidden="true" />
                    {/* 話者の名前は、再検出が終わると置き換わるので処理中は触らせない（Issue #102）。 */}
                    <div inert={processing} className={cx("min-w-0", processing && "opacity-60")}>
                      <SpeakerChips
                        speakers={speakers}
                        recordingId={id}
                        onRenamed={onRenamed}
                        onListen={audioSrc ? listenTo : undefined}
                        locked={generating !== null}
                      />
                    </div>
                  </>
                )}
                {canDiarize && (
                  <button
                    onClick={() => void startDiarize()}
                    disabled={starting || lineEditing}
                    title={lineEditing ? t.detail.finishLineEdit : t.detail.runDiarizeDesc}
                    className="inline-flex h-6 shrink-0 items-center gap-1 rounded-md border border-border-3 px-2 text-[11px] text-sub transition-colors hover:bg-hover hover:text-ink disabled:opacity-50"
                  >
                    {starting && <Spinner size={11} />}
                    {page.diarize}
                  </button>
                )}
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              {/* 質問する（#37）。文字起こしがあれば出す（#423）。 */}
              {hasTranscript && (
                <button
                  onClick={() => setAskOpen(true)}
                  className="inline-flex h-8 items-center gap-1.5 rounded-ctl border border-border-3 bg-surface-2 px-2.5 text-[12px] text-body transition-colors hover:bg-hover"
                >
                  <SparklesIcon size={13} className="text-brand-lighter" />
                  {t.detail.ask.open}
                </button>
              )}
              <SharePopover
                key={detail.recording.id}
                detail={detail}
                customTemplates={customTemplates}
                textless={!hasTranscript && summaries.length === 0}
                disabled={!hasTranscript && summaries.length === 0 && !hasAudioFile}
              />
              <MoreMenu items={moreItems} width={200} bordered />
            </div>
          </div>
        </div>
      </header>

      <div
        ref={scrollRef}
        className="relative min-h-0 flex-1 overflow-y-auto"
        // 利用者が自分でスクロールしたら追従をやめる。自動追従のスクロールは autoScrollUntil で除く。
        onScroll={() => {
          if (playing && Date.now() > autoScrollUntil.current) setFollowing(false);
        }}
      >
        <div ref={contentRef} className="relative mx-auto w-full max-w-[720px] px-6 pb-6">
          {/* タブ（議事録／文字起こし。会議中に翻訳したときだけ「翻訳」）。 */}
          <div className="sticky top-0 z-10 mb-4 flex items-center border-b border-line bg-bg pt-3">
            <TabButton active={tab === "minutes"} onClick={() => setTab("minutes")}>
              {page.tabs.minutes}
            </TabButton>
            <TabButton active={tab === "transcript"} onClick={() => setTab("transcript")}>
              {page.tabs.transcript}
            </TabButton>
            {showTranslations && (
              <TabButton active={tab === "translations"} onClick={() => setTab("translations")}>
                {page.tabs.translations}
              </TabButton>
            )}
            {hasTranscript && tab === "transcript" && (
              <button
                onClick={() => {
                  setSearchOpen(true);
                  requestAnimationFrame(() => searchInputRef.current?.focus());
                }}
                aria-label={t.detail.find.open}
                title={`${t.detail.find.open}（⌘F）`}
                className="ml-auto mb-1 rounded-tag p-1.5 text-muted transition-colors hover:bg-hover hover:text-ink"
              >
                <SearchIcon size={14} />
              </button>
            )}
          </div>

          {/* 文字起こしはあるが、話者の再検出などが動いている・失敗したとき（本文はそのまま出す）。 */}
          {hasTranscript && processing && job && (
            <div role="status" className="mb-4 flex items-center gap-3 rounded-card border border-border-2 bg-surface-2 px-4 py-3">
              {queued ? <ClockIcon size={16} className="text-muted" /> : <Spinner size={16} />}
              <div className="min-w-0 flex-1">
                <div className="text-[13px] font-semibold text-ink">
                  {queued ? page.queuedTitle : page.working[jobKind]}
                </div>
                {jobDetail && <div className="mt-0.5 text-[12px] text-muted">{jobDetail}</div>}
              </div>
              <button
                onClick={stopJob}
                disabled={canceling}
                className="shrink-0 text-[12px] text-sub underline underline-offset-4 hover:text-ink disabled:opacity-60"
              >
                {canceling ? t.job.canceling : page.stop}
              </button>
            </div>
          )}
          {hasTranscript && jobFailed && job && (
            <div role="alert" className="mb-4 flex items-center justify-between gap-3 rounded-card border border-red/40 bg-red/8 px-4 py-3">
              <span className="text-[13px] text-red-light">
                {page.failed[jobKind]}
                {job.error ? `: ${translateError(job.error, t)}` : ""}
              </span>
              <button
                onClick={() => void (job.kind === "diarize" ? startDiarize() : startTranscribe())}
                disabled={starting || lineEditing}
                title={lineEditing ? t.detail.finishLineEdit : undefined}
                className="h-8 shrink-0 rounded-ctl border border-red/40 px-3 text-[12px] font-medium text-red-light transition-colors hover:bg-red/12 disabled:opacity-50"
              >
                {page.retry}
              </button>
            </div>
          )}

          {tab === "transcript" && ((liveLoadFailed && !hasTranscript) || translationLoadFailed) && (
            <p role="alert" className="mb-4 rounded-card border border-amber/35 bg-amber/8 px-4 py-3 text-[13px] text-sub">
              {[
                liveLoadFailed && !hasTranscript ? t.detail.liveTranscript.failed : null,
                translationLoadFailed ? t.meeting.translation.savedFailed : null,
              ]
                .filter(Boolean)
                .join(" ")}
            </p>
          )}
          {tab === "minutes" ? (
            <div className="flex flex-col gap-6">
              {genError && (
                <p role="alert" className="rounded-card border border-red/40 bg-red/8 px-4 py-3 text-[13px] text-red-light">
                  {genError}
                </p>
              )}
              {sections.map((s) => (
                <section key={s.template_id}>
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <span className="flex min-w-0 items-center gap-2">
                      <h2 className="truncate text-[12px] font-bold text-brand-light">
                        {templateLabel(s.template_id)}
                      </h2>
                      {/* 後付け話者分離などで古くなった要約に注意（ADR-0024）。 */}
                      {s.stale && (
                        <span
                          title={t.detail.summaryStaleTitle}
                          className="shrink-0 rounded-full bg-amber/15 px-2 py-0.5 text-[11px] font-medium text-amber"
                        >
                          {t.detail.summaryStale}
                        </span>
                      )}
                    </span>
                    {generating === s.template_id ? (
                      <span className="inline-flex shrink-0 items-center gap-3">
                        <span role="status" className="inline-flex items-center gap-1.5 text-[12px] text-sub">
                          <Spinner size={12} />
                          {genLabel(page.redoing)}
                        </span>
                        <button
                          onClick={stopSummary}
                          aria-label={`${page.stop} ${templateLabel(s.template_id)}`}
                          className="text-[12px] text-dim transition-colors hover:text-sub"
                        >
                          {page.stop}
                        </button>
                      </span>
                    ) : !isBuiltin(s.template_id) && !customTemplate(s.template_id) && !templatesLoading ? null : (
                      // 消した（または読めない）自分のテンプレートからは作り直せない。読み込み中は押せずに出す（Issue #324）。
                      <button
                        onClick={() => void makeSummary(s.template_id)}
                        disabled={
                          !canSummarize ||
                          generating !== null ||
                          lineEditing ||
                          (templatesLoading && !isBuiltin(s.template_id))
                        }
                        title={lineEditing ? t.detail.finishLineEdit : undefined}
                        aria-label={`${page.redo} ${templateLabel(s.template_id)}`}
                        className="inline-flex shrink-0 items-center gap-1 text-[12px] text-dim transition-colors hover:text-sub disabled:opacity-50"
                      >
                        <RefreshIcon size={13} />
                        {page.redo}
                      </button>
                    )}
                  </div>
                  <div
                    className={cx(
                      "text-[14px] leading-relaxed text-speech transition-opacity",
                      generating === s.template_id && "opacity-50",
                    )}
                  >
                    {(() => {
                      const body = withoutLeadHeading(s.content, s.template_id);
                      // 新しい議事録（Issue #222）は「やること」の箇条書きの代わりにチェックボックスの行を出す。
                      // やることにチェックボックスの行で出せない文（続きの行、`+` の箇条書き）があれば、隠さないよう本文のまま出す。
                      const split = s.action_items.length > 0 ? splitTodoSection(body) : null;
                      if (!split || !split.plain) return <MinutesText text={body} onSeek={seekMinutes} {...flowPlay} />;
                      return (
                        <>
                          <MinutesText text={split.before} onSeek={seekMinutes} {...flowPlay} />
                          <ActionItemRows
                            items={s.action_items}
                            pending={(i) => generating === s.template_id || pendingTodos.has(todoKey(s.template_id, i))}
                            onToggle={(i, a, done) => void toggleActionItem(s.template_id, i, a, done)}
                          />
                          {split.after.trim() && (
                            <div className="mt-4">
                              <MinutesText text={split.after} onSeek={seekMinutes} {...flowPlay} />
                            </div>
                          )}
                        </>
                      );
                    })()}
                  </div>
                  {/* 以前の議事録・やること（見出しが無い）は、本文の後ろに並べる。 */}
                  {s.action_items.length > 0 && !splitTodoSection(withoutLeadHeading(s.content, s.template_id)) && (
                    <div className="mt-1">
                      <ActionItemRows
                        items={s.action_items}
                        pending={(i) => generating === s.template_id || pendingTodos.has(todoKey(s.template_id, i))}
                        onToggle={(i, a, done) => void toggleActionItem(s.template_id, i, a, done)}
                      />
                    </div>
                  )}
                </section>
              ))}
              {!hasMinutes &&
                (canSummarize ? (
                  <div className="flex items-center justify-between gap-4 rounded-card border border-border-2 bg-surface-2 px-4 py-3.5">
                    <span className="text-[13px] text-sub">
                      {summaries.length > 0 ? page.minutesMore : page.minutesNone}
                    </span>
                    {generating === "minutes" ? (
                      <span className="inline-flex h-9 shrink-0 items-center gap-3">
                        <span role="status" className="inline-flex items-center gap-2 text-[13px] text-sub">
                          <Spinner size={14} />
                          {genLabel(page.creating)}
                        </span>
                        <button
                          onClick={stopSummary}
                          aria-label={`${page.stop} ${templateLabel("minutes")}`}
                          className="text-[13px] text-dim transition-colors hover:text-sub"
                        >
                          {page.stop}
                        </button>
                      </span>
                    ) : (
                      <button
                        onClick={() => void makeSummary("minutes")}
                        disabled={generating !== null || lineEditing}
                        title={lineEditing ? t.detail.finishLineEdit : undefined}
                        className="inline-flex h-9 shrink-0 items-center gap-1.5 rounded-ctl bg-brand px-4 text-[13px] font-semibold text-on-brand transition-[filter] hover:brightness-110 disabled:opacity-50"
                      >
                        <SparklesIcon size={14} />
                        {t.detail.createMinutes}
                      </button>
                    )}
                  </div>
                ) : (
                  summaries.length === 0 && (
                    <p className="py-16 text-center text-[13px] text-muted">
                      {processing ? t.detail.needsJobDone : page.minutesNeedsTranscript}
                    </p>
                  )
                ))}
              {/* 自分のテンプレートから作る（Issue #324）。まだ要約の無いものだけを選べる。 */}
              {canSummarize && (newCustom || freeCustoms.length > 0) && (
                <div className="flex items-center justify-end">
                  {newCustom ? (
                    <span className="inline-flex h-9 shrink-0 items-center gap-3">
                      <span role="status" className="inline-flex items-center gap-2 text-[13px] text-sub">
                        <Spinner size={14} />
                        {genLabel(page.creating)}
                      </span>
                      <button
                        onClick={stopSummary}
                        aria-label={`${page.stop} ${templateLabel(newCustom)}`}
                        className="text-[13px] text-dim transition-colors hover:text-sub"
                      >
                        {page.stop}
                      </button>
                    </span>
                  ) : (
                    <MoreMenu
                      label={t.detail.createFromTemplate}
                      disabled={generating !== null || lineEditing}
                      width={240}
                      items={freeCustoms.map((c) => ({
                        key: c.id,
                        label: c.name,
                        onSelect: () => void makeSummary(c.id),
                        disabled: generating !== null || lineEditing,
                      }))}
                    >
                      <SparklesIcon size={14} />
                      {t.detail.createFromTemplate}
                    </MoreMenu>
                  )}
                </div>
              )}
              {/* 定例のまとめ（#431）。同じ名前の録音がほかにあれば出す。 */}
              {hasSeries && (
                <button
                  onClick={() => navigate({ view: "digest", id })}
                  className="inline-flex items-center gap-1 self-start text-[12px] text-brand-light transition-colors hover:text-brand-lighter"
                >
                  {t.digest.open}
                  <ArrowUpRightIcon size={13} />
                </button>
              )}
            </div>
          ) : tab === "translations" && translationRows ? (
            <SavedTranslationRows rows={translationRows} />
          ) : hasTranscript ? (
            <>
              {searchOpen && (
                <div className="sticky top-12 z-10 -mx-1 mb-2 flex items-center gap-2 rounded-ctl border border-border-2 bg-surface px-2.5 py-1.5 shadow-pop">
                  <SearchIcon size={14} className="shrink-0 text-muted" />
                  <input
                    ref={searchInputRef}
                    value={query}
                    onChange={(e) => {
                      setQuery(e.target.value);
                      setMatchPos(0);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        moveMatch(e.shiftKey ? -1 : 1);
                      } else if (e.key === "Escape") {
                        e.preventDefault();
                        closeSearch();
                      }
                    }}
                    placeholder={t.detail.find.placeholder}
                    aria-label={t.detail.find.placeholder}
                    className="min-w-0 flex-1 bg-transparent text-[13px] text-ink placeholder:text-dim"
                  />
                  <span className="shrink-0 font-mono text-[11px] text-muted tnum" aria-live="polite">
                    {q ? t.detail.find.count(matches.length ? Math.min(matchPos, matches.length - 1) + 1 : 0, matches.length) : ""}
                  </span>
                  <button
                    onClick={() => moveMatch(-1)}
                    disabled={!matches.length}
                    aria-label={t.detail.find.prev}
                    title={`${t.detail.find.prev}（Shift+Enter）`}
                    className="rounded-tag px-1.5 py-0.5 text-[12px] text-sub hover:bg-hover disabled:opacity-40"
                  >
                    ↑
                  </button>
                  <button
                    onClick={() => moveMatch(1)}
                    disabled={!matches.length}
                    aria-label={t.detail.find.next}
                    title={`${t.detail.find.next}（Enter）`}
                    className="rounded-tag px-1.5 py-0.5 text-[12px] text-sub hover:bg-hover disabled:opacity-40"
                  >
                    ↓
                  </button>
                  <button
                    onClick={closeSearch}
                    aria-label={t.common.close}
                    className="rounded-tag p-1 text-muted hover:bg-hover hover:text-ink"
                  >
                    <XIcon size={13} />
                  </button>
                </div>
              )}
              <TranscriptTranslationBar
                translation={transcriptTranslation}
                language={detail.transcript.language}
                segments={detail.transcript.segments}
              />
              <TranscriptList
                segments={detail.transcript.segments}
                speakers={detail.speakers}
                translate={transcriptTranslation.target ? transcriptTranslation.translationOf : undefined}
                // 話者が 1 人も居ない録音（話者分離していない）では訂正の選択肢が無いので出さない。
                // 処理中（話者の再検出など）は、ジョブ完了で上書きされる訂正を受け付けない（Issue #102）。
                onSpeakerClick={speakers.length > 0 && !processing && !generating ? openFix : undefined}
                activeIdx={activeIdx}
                onSeek={audioSrc ? seekToSegment : undefined}
                query={searchOpen ? query : ""}
                currentMatchIdx={currentMatchIdx}
                // 話者の訂正と同じく、処理中・要約を作っている間は本文も直させない（Issue #308）。
                // ジョブを積んでいる途中（starting）も開かせない。積み終わると閉じて打った文字が消える。
                edit={
                  !processing && !generating && !starting
                    ? {
                        idx: editingIdx,
                        draft: lineEdit?.draft ?? "",
                        saving: lineEdit?.saving ?? false,
                        lockedTitle: t.detail.finishLineEdit,
                        onEdit: openLine,
                        onDraft: setLineDraft,
                        onSave: saveSegmentText,
                      }
                    : undefined
                }
              />
            </>
          ) : draftRows ? (
            // 最終の文字起こしが無い会議は、会議中に出した文字を仮に見せる（ADR-0048）。
            // 文字起こし中も見られるように、進み具合はその上に出す。
            <div>
              {jobState ?? (
                <div className="mb-4 flex items-center justify-between gap-4 rounded-card border border-amber/35 bg-amber/8 px-4 py-3">
                  <span className="text-[13px] text-sub">{page.draftNote}</span>
                  {transcribeButton}
                </div>
              )}
              {jobState && <p className="mb-3 text-[13px] text-sub">{page.draftNote}</p>}
              <ol className="divide-y divide-line">
                {draftRows.map((row) => (
                  <li key={row.caption_id} className="whitespace-pre-wrap py-2.5 text-[15px] leading-relaxed text-speech">
                    {row.text}
                    {!row.committed && (
                      <span className="ml-2 text-[11px] text-faint">{t.detail.liveTranscript.unfinished}</span>
                    )}
                  </li>
                ))}
              </ol>
            </div>
          ) : jobState ? (
            jobState
          ) : canTranscribe ? (
            <div className="flex flex-col items-center gap-3 py-16 text-center">
              <div className="text-[15px] font-semibold text-ink">{page.untranscribedTitle}</div>
              {transcribeButton}
              <label className="flex items-center gap-2 text-[12px] text-sub">
                <Toggle
                  checked={transcribeDiarize}
                  onChange={setTranscribeDiarize}
                  label={page.alsoDiarize}
                />
                {page.alsoDiarize}
              </label>
            </div>
          ) : (
            <EmptyState title={t.detail.noTranscriptTitle} />
          )}

          {/* 発言 1 行だけの話者訂正（Issue #19）。押した話者チップの下に小さく出す。 */}
          {fixingSeg && fixAt && tab === "transcript" && (
            <div
              ref={fixRef}
              role="dialog"
              aria-label={t.composite.fixSpeakerHeading}
              style={{ top: fixAt.top, left: fixAt.left }}
              className="absolute z-30 w-[200px] rounded-card border border-border-3 bg-popover p-1.5 shadow-pop"
            >
              <div className="px-2 pb-1 pt-1 text-[11px] font-medium text-muted">
                {t.composite.fixSpeakerHeading}
              </div>
              {speakers.map((sp) => (
                <button
                  key={sp.id}
                  type="button"
                  onClick={() => void fixSegmentSpeaker(fixingSeg.idx, sp.id)}
                  className="flex w-full items-center gap-2 rounded-ctl px-2 py-1.5 text-left text-[13px] text-ink transition-colors hover:bg-hover"
                >
                  <span
                    className="h-2 w-2 shrink-0 rounded-full"
                    style={{ background: speakerChipStyle(sp.id).color }}
                  />
                  <span className="min-w-0 flex-1 truncate">{speakerName(sp.id, speakers, lang)}</span>
                  {sp.id === fixingSeg.speaker_id && <CheckIcon size={13} className="shrink-0 text-brand-light" />}
                </button>
              ))}
              {/* その話者の発言がこの 1 行だけなら出さない。移すと発言ゼロの話者が残り、
                  消す操作も無いので、押すたびに空のチップが増えてしまう。 */}
              {/* 会議の自分（マイク）の発言は出さない。話者の再実行で相手の話者に組み込まれてしまう。 */}
              {fixingSeg.speaker_id !== "self" &&
                (fixingSeg.speaker_id === null ||
                  (detail?.transcript.segments ?? []).some(
                    (x) => x.idx !== fixingSeg.idx && x.speaker_id === fixingSeg.speaker_id,
                  )) && (
                <>
                  <div className="mx-1 my-[5px] h-px bg-border-3" />
                  <button
                    type="button"
                    onClick={() => void fixSegmentToNewSpeaker(fixingSeg.idx)}
                    className="flex w-full items-center gap-2 rounded-ctl px-2 py-1.5 text-left text-[13px] text-ink transition-colors hover:bg-hover"
                  >
                    <PlusIcon size={13} className="shrink-0 text-muted" />
                    <span className="min-w-0 flex-1 truncate">{t.composite.fixSpeakerToNew}</span>
                  </button>
                </>
              )}
            </div>
          )}

          {/* 追従をやめている間だけ、再生位置へ戻るボタンを下に浮かべる。 */}
          {playing && !following && tab === "transcript" && (
            <div className="pointer-events-none sticky bottom-2 flex justify-center">
              <button
                onClick={() => setFollowing(true)}
                className="pointer-events-auto rounded-full border border-border-3 bg-popover px-3.5 py-1.5 text-[12px] font-medium text-body shadow-pop transition-colors hover:bg-hover"
              >
                {t.detail.audio.follow}
              </button>
            </div>
          )}
        </div>
      </div>

      {/* 再生バー（下に固定）。音声の無い録音では出さない。 */}
      {audioSrc && (
        <div className="shrink-0 border-t border-line bg-surface">
          <div className="mx-auto w-full max-w-[720px] px-6 py-3">
            <AudioPlayer
              ref={playerRef}
              src={audioSrc}
              fallbackDurationMs={rec.duration_ms}
              onTime={setPlayMs}
              onPlayingChange={setPlaying}
            />
          </div>
        </div>
      )}

      <TemplateModal
        key={`tpl-${id}`}
        open={modalOpen}
        onClose={() => setModalOpen(false)}
        recordingId={id}
        transcript={detail.transcript}
        onCreated={onCreated}
        presetTemplate={presetTemplate}
        customName={isBuiltin(presetTemplate) ? undefined : templateLabel(presetTemplate)}
        replaces={!!findSummary(summaries, presetTemplate)}
      />
      <AskDrawer
        key={`ask-${id}`}
        open={askOpen}
        onClose={() => setAskOpen(false)}
        title={title}
        recordingId={id}
        onSeek={seekMinutes}
      />
      <ConfirmDialog
        open={confirmCancel}
        title={t.job.cancelConfirmTitle}
        body={t.job.cancelConfirmBody}
        confirmLabel={t.job.cancelConfirm}
        onConfirm={() => void onCancelJob()}
        onCancel={() => setConfirmCancel(false)}
      />
      <ConfirmDialog
        open={confirmCloudTitle}
        title={t.history.generateTitleCloudTitle}
        body={t.history.generateTitleCloudBody}
        confirmLabel={t.history.generateTitleCloudConfirm}
        tone="primary"
        onConfirm={() => void runGenerateTitle()}
        onCancel={() => setConfirmCloudTitle(false)}
      />
      <ConfirmDialog
        open={confirmDel}
        title={page.deleteTitle}
        body={page.deleteBody}
        confirmLabel={page.deleteConfirm}
        cancelLabel={t.history.keep}
        busy={deleting}
        onConfirm={onDelete}
        onCancel={() => setConfirmDel(false)}
      />

    </div>
  );
}

/** 本文の先頭が見出し名と同じ見出し（「## 要約」など）なら外す。見出しは議事録タブ側が出すので二重になる。 */
/** やることのチェックボックスの行（担当・期限は右に小さく）。本文ごと押せる（Issue #336）。 */
function ActionItemRows({
  items,
  pending,
  onToggle,
}: {
  items: Summary["action_items"];
  pending: (index: number) => boolean;
  onToggle: (index: number, item: ActionItem, done: boolean) => void;
}) {
  return (
    <ul className="mt-2 flex flex-col gap-2">
      {items.map((a, j) => (
        <li key={j} className="flex items-start gap-2.5 text-[14px] text-speech">
          <TodoCheck text={a.text} done={!!a.done} disabled={pending(j)} onChange={(done) => onToggle(j, a, done)} />
          {(a.assignee || a.due) && (
            <span className="shrink-0 pt-0.5 text-[12px] text-muted">{[a.assignee, a.due].filter(Boolean).join(" · ")}</span>
          )}
        </li>
      ))}
    </ul>
  );
}

export function withoutLeadHeading(content: string, templateId: string): string {
  const names = [dicts.ja, dicts.en].flatMap((d) => [
    d.detail.templateNames[templateId],
    (d.output.templateLabels as Record<string, string>)[templateId],
  ]);
  const m = /^\s*#{1,6}\s+(.+?)\s*\n/.exec(content);
  if (!m || !names.some((n) => n && n.toLowerCase() === m[1].toLowerCase())) return content;
  return content.slice(m[0].length);
}

/** 議事録の本文。「話の流れ」の各話題の時刻は、押すとそこから再生するボタンにする（Issue #392）。 */
// 帯（Issue #397）は各話題の長さと今の話題を示す。下の一覧に同じボタンがあるので、読み上げと Tab からは外す。
function MinutesText({
  text,
  onSeek,
  durationMs,
  playMs,
}: {
  text: string;
  onSeek: (ms: number) => (() => void) | undefined;
  /** The length of the recording, or null without an audio file (no bar). */
  durationMs: number | null;
  /** The playback position, or null when nothing has played (no mark). */
  playMs: number | null;
}) {
  const flow = useMemo(() => splitFlowSection(text), [text]);
  if (!flow) return <Markdown text={text} />;
  const pieces = topicPieces(flow.topics, durationMs);
  const current = playMs === null ? -1 : topicAt(flow.topics, playMs);
  return (
    <div className="flex flex-col gap-2.5">
      <Markdown text={flow.before} />
      {pieces && (
        <div aria-hidden className="flex h-2 gap-0.5" data-topic-bar>
          {pieces.map((p, i) => {
            const topic = p.topic === null ? null : flow.topics[p.topic];
            const style = { flexGrow: p.share, flexBasis: 0 };
            if (!topic) return <span key={i} className="min-w-1 rounded-full bg-line" style={style} />;
            return (
              <button
                key={i}
                tabIndex={-1}
                onClick={onSeek(topic.ms)}
                title={`${topic.time} ${topic.text.replace(/\*/g, "")}`}
                data-current={p.topic === current || undefined}
                className={cx(
                  "min-w-1 rounded-full transition-colors",
                  p.topic === current ? "bg-brand" : "bg-border-3 hover:bg-dim",
                )}
                style={style}
              />
            );
          })}
        </div>
      )}
      <FlowRows topics={flow.topics} current={current} onSeek={onSeek} />
      {flow.after.trim() && <Markdown text={flow.after} continued />}
    </div>
  );
}

const FlowRows = memo(function FlowRows({
  topics,
  current,
  onSeek,
}: {
  topics: FlowTopic[];
  current: number;
  onSeek: (ms: number) => (() => void) | undefined;
}) {
  const { t } = useI18n();
  return (
    <ul className="flex flex-col gap-1 text-[15px] leading-[1.75] text-body">
      {topics.map((topic, i) => {
        const play = onSeek(topic.ms);
        return (
          <li
            key={i}
            aria-current={i === current || undefined}
            className={cx("-mx-1 flex gap-2 rounded-tag px-1", i === current && "bg-hover")}
          >
            {play ? (
              <button
                data-seek
                onClick={play}
                title={t.composite.playFromHere}
                aria-label={`${t.composite.playFromHere} ${topic.time}`}
                className="h-fit shrink-0 rounded-tag px-1 pt-1 font-mono text-[11px] tnum text-dim transition-colors hover:bg-selected hover:text-brand-light"
              >
                {topic.time}
              </button>
            ) : (
              <span className="shrink-0 px-1 pt-1 font-mono text-[11px] text-dim tnum">{topic.time}</span>
            )}{" "}
            <div className="min-w-0 flex-1">
              {renderInline(topic.text)}
              {topic.more && <Markdown text={topic.more} className="mt-1" />}
            </div>
          </li>
        );
      })}
    </ul>
  );
});
