// Recording details share a column for heading, content and playback.
import { memo, useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { getJobStart, getStageStart, markJobStart } from "@/lib/jobClock";
import { setShownJob } from "@/lib/jobFocus";
import { recordingChanged, recordingOpened } from "@/lib/minutesFolder";
import { inflightSummary, isDetailOpen, markDetailOpen, markEditing, startSummary, type InflightSummary, isOldestInflight, subscribeInflight, onSummaryRestored, summaryRestored } from "@/lib/inflightSummaries";
import { useApp } from "@/lib/app";
import { cx } from "@/lib/cx";
import { linesWith, onLinesReplaced } from "@/lib/find";
import { hasShortcutKey, isWindows } from "@/lib/platform";
import {
  cancelSummarize,
  isSummarizeCancelled,
  restorePreviousSummary,
  cancelJob,
  deleteRecording,
  diarizeRecording,
  editSummary,
  generateTitle,
  getRecording,
  getSettings,
  listJobs,
  listSummaryTemplates,
  listLiveCaptions,
  listLiveTranslations,
  audioServes,
  recordingAudioExports,
  type AudioExports,
  listRecordingAudio,
  recordingAudioSrc,
  renameRecording,
  seriesDigest,
  setActionItemDone,
  transcribeRecording,
  transcriptionModelInfo,
  useJobUpdate,
  setSegmentSpeaker,
  setSegmentNewSpeaker,
  updateSegmentText,
  summarize,
  useSummarizeProgress,
} from "@/lib/tauri";
import { dicts, translateError, useI18n } from "@/i18n";
import {
  formatRecordingSpan,
  formatTimestamp,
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
import { editorKey, EmptyState, SpeechBubble, TranscriptList } from "@/components/composite";
import {
  AlertIcon,
  ArrowUpRightIcon,
  CheckIcon,
  ClockIcon,
  PencilIcon,
  PlusIcon,
  RefreshIcon,
  SearchIcon,
  SparklesIcon,
  XIcon,
} from "@/components/icons";
import { forgetRecording } from "@/lib/asks";
import { onRestored } from "@/features/backup/backupWork";
import { SpeakingShare } from "./SpeakingShare";
import { PassageBar } from "./PassageBar";
import { isRemoving, onPassageSettled, passageBetween, sameLines, watchRemoving, withoutPassage } from "./passage";
import { DeleteAudioDialog, type AudioToDelete } from "@/features/audioStorage/DeleteAudioDialog";
import { newTerms, replacedTerms } from "@/features/dictation/dictations";
import { TermOffer } from "@/features/dictation/TermOffer";
import { ReplaceRow } from "./ReplaceRow";
import { SpeakerChips } from "./SpeakerChips";
import { NoteTab } from "./NoteTab";
import { ParticipantsButton } from "./ParticipantsButton";
import { TagsButton } from "./TagsButton";
import { SharePopover } from "./SharePopover";
import { SummaryEditor } from "./SummaryEditor";
import { TemplateModal } from "./TemplateModal";
import { AskDrawer } from "./AskDrawer";
import { SavedTranslationRows } from "./SavedTranslations";
import { TranscriptTranslationBar } from "./TranscriptTranslationBar";
import { useTranscriptTranslation } from "@/lib/useTranscriptTranslation";
import { AudioPlayer, type AudioPlayerHandle } from "./AudioPlayer";
import { Markdown, renderInline } from "@/lib/markdown";
import { splitFlowSection, splitTodoSection, topicAt, topicPieces, type FlowTopic } from "@/lib/minutes";
import { getDiarizePref, setDiarizePref } from "@/lib/prefs";
import { dropLineDraft, keepLineDraft, lineDraft } from "@/lib/lineDrafts";
import { dropSummaryDraft, keepSummaryDraft, summaryDraft } from "@/lib/summaryDrafts";
import { useUnsavedText } from "@/lib/unsavedText";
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

export function DetailView({ id, line, find, note }: { id: string; line?: number; find?: string; note?: boolean }) {
  const { navigate, toast, refreshRecents, meeting, meetingStarting } = useApp();
  // Only macOS keeps the sound of the app itself out of the recording of a meeting (ADR-0084).
  const playbackBlocked = isWindows && !meeting.micOnly && (meetingStarting || meeting.status === "capturing");
  const { t, lang } = useI18n();
  // Custom templates are undefined until loaded (#324).
  const [customTemplates, setCustomTemplates] = useState<CustomTemplate[] | null>();
  useEffect(() => {
    const read = () =>
      void listSummaryTemplates().then(
        (l) => setCustomTemplates(l.custom),
        () => setCustomTemplates(null),
      );
    read();
    return onRestored(read);
  }, []);
  const templatesLoading = customTemplates === undefined;
  const isBuiltin = (id: string) => id in t.detail.templateNames;
  const customTemplate = (id: string) => customTemplates?.find((c) => c.id === id);
  // Resolve template labels even for deleted or unreadable templates.
  const templateLabel = (id: string): string =>
    t.detail.templateNames[id] ?? customTemplate(id)?.name ?? (templatesLoading ? "" : t.detail.customTemplate);
  const [detail, setDetail] = useState<RecordingDetail | null>(null);
  // Recheck series membership after title changes (#431).
  const [hasSeries, setHasSeries] = useState(false);
  const savedTitle = detail?.recording.title;
  useEffect(() => {
    if (savedTitle === undefined) return; // Not loaded yet.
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
  // Pending task saves by recording, template and position (#336).
  const [pendingTodos, setPendingTodos] = useState<ReadonlySet<string>>(new Set());
  const [audioSrc, setAudioSrc] = useState<string | null>(null);
  // Null until the files were looked up, and if that failed.
  const [audio, setAudio] = useState<AudioExports | null>(null);
  const [audioError, setAudioError] = useState<string | null>(null);
  // Keep sharing available for audio without a transcript.
  const hasAudioFile = !!audio && (audio.kinds.length > 0 || audio.notWav);
  const [audioToDelete, setAudioToDelete] = useState<AudioToDelete | null>(null);
  // The lines at both ends of a passage to remove (ADR-0095). Null while none is being chosen.
  const [cut, setCut] = useState<{ from: number; to: number } | "empty" | null>(null);
  const closeCut = useCallback(() => setCut(null), []);
  const pickLine = useCallback(
    // A third click begins anew.
    (seg: Segment) => setCut((c) => (c && c !== "empty" && c.from === c.to && c.from !== seg.idx ? { from: c.from, to: seg.idx } : { from: seg.idx, to: seg.idx })),
    [],
  );
  const cutSegments = detail?.transcript.segments;
  const passage = useMemo(
    () => (cut && cut !== "empty" && cutSegments ? passageBetween(cutSegments, cut.from, cut.to) : null),
    [cut, cutSegments],
  );
  // Read when an answer of the backend arrives, which can be after the lines changed.
  const linesNow = useRef(cutSegments);
  linesNow.current = cutSegments;
  const pickedLines = useMemo(() => new Set(passage?.lines.map((l) => l.idx)), [passage]);
  // Counts the removals, after which the saved captions are read again.
  const [cutsDone, setCutsDone] = useState(0);
  // Counts the reads, so that a late answer changes nothing for another recording.
  const audioRead = useRef(0);
  const readAudio = useCallback(() => {
    const read = ++audioRead.current;
    // The second call says it if the files cannot be read.
    recordingAudioSrc(id)
      .then((src) => {
        if (read !== audioRead.current) return;
        setAudioSrc(src);
      })
      .catch(() => {});
    recordingAudioExports(id)
      .then((a) => {
        if (read !== audioRead.current) return;
        setAudio(a);
        setAudioError(null);
      })
      .catch((e) => {
        if (read === audioRead.current) setAudioError(String(e));
      });
  }, [id]);
  // Follow AudioPlayer position in the transcript (#110).
  const playerRef = useRef<AudioPlayerHandle>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [playMs, setPlayMs] = useState(0);
  const [playing, setPlaying] = useState(false);
  // Another file is another player, which stands at the start.
  useEffect(() => {
    setPlaying(false);
    setPlayMs(0);
  }, [audioSrc]);
  // Follow playback until the user scrolls manually.
  const [following, setFollowing] = useState(true);
  // Allow automatic scroll events until this deadline.
  const autoScrollUntil = useRef(0);
  // Open search with Cmd+F. Enter and Shift+Enter move between hits (#111).
  const [searchOpen, setSearchOpen] = useState(false);
  const [query, setQuery] = useState("");
  // The line the search last went to, or null before that. A correction can take it out of the matches.
  const [shownMatch, setShownMatch] = useState<number | null>(null);
  // Counts the moves, so that each one scrolls, also to the line that is current already.
  const [moves, setMoves] = useState(0);
  // The new text for what the search marks, or null while that row is closed (#621).
  const [replacement, setReplacement] = useState<string | null>(null);
  // New words of the last correction, under its line or, after "Replace all", under the search (#625).
  const [offer, setOffer] = useState<{ at: number | "search"; terms: string[] } | null>(null);
  // Counts the corrections, so that settings read late offer nothing for an earlier one.
  const offerRun = useRef(0);
  const closeOffer = useCallback(() => {
    offerRun.current++;
    setOffer(null);
  }, []);
  const offerTerms = useCallback(
    async (at: number | "search", termsIn: (known: string[]) => string[]) => {
      closeOffer();
      const run = offerRun.current;
      try {
        const [settings, models] = await Promise.all([getSettings(), transcriptionModelInfo()]);
        // Cohere takes no terms (ADR-0066).
        const model = models.choices.find((m) => m.file === settings.transcription_model.trim());
        if (run !== offerRun.current || model?.engine === "cohere") return;
        setOffer({ at, terms: termsIn(settings.dictionary) });
      } catch {
        // Without the settings there is only no offer.
      }
    },
    [closeOffer],
  );
  // Both stick to the same place, and the search moves the lines.
  useEffect(() => {
    if (searchOpen) setCut(null);
  }, [searchOpen]);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const matches = searchOpen && detail ? linesWith(detail.transcript.segments, query) : [];
  useUnsavedText(!!replacement?.trim() && matches.length > 0);
  // The match after a corrected line takes its place.
  const matchPos = Math.max(0, matches.findIndex((idx) => idx >= (shownMatch ?? 0)));
  const currentMatchIdx = matches[matchPos] ?? null;
  const moveMatch = (step: number) => {
    if (!matches.length) return;
    setFollowing(false);
    // The first move after a correction goes to the match that took the place, not past it.
    const by = step > 0 && currentMatchIdx !== shownMatch ? 0 : step;
    setShownMatch(matches[(matchPos + by + matches.length) % matches.length]);
    setMoves((n) => n + 1);
  };
  const closeSearch = () => {
    setSearchOpen(false);
    setQuery("");
    setShownMatch(null);
    setReplacement(null);
    closeOffer();
  };
  useEffect(() => {
    if (currentMatchIdx == null) return;
    setShownMatch(currentMatchIdx);
    scrollRef.current
      ?.querySelector<HTMLElement>(`[data-seg-idx="${currentMatchIdx}"]`)
      ?.scrollIntoView({ block: "center", behavior: "smooth" });
    // Only the search moves the transcript, not a line that starts or stops to match when it is corrected.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searchOpen, query, moves, loading]);
  const seekToSegment = useCallback((seg: Segment) => {
    setFollowing(true);
    playerRef.current?.seek(seg.start_ms, true);
  }, []);
  // Play from topic timestamps when audio exists (#392).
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
  // Show topics and highlight the active one during playback (#397).
  const flowPlay = {
    durationMs: audioSrc ? (recDurationMs ?? null) : null,
    playMs: audioSrc && (playing || playMs > 0) ? playMs : null,
  };

  // Center an offscreen active line only while following playback.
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

  // Keep Space shortcuts out of inputs, dialogs and buttons.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (hasShortcutKey(e) && !e.shiftKey && e.key.toLowerCase() === "f") {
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
      // A range input such as the volume slider does nothing with Space, so it still plays and pauses.
      const onRange = !!el?.closest("input[type=range]");
      if (!onSeekButton && !onRange && (typing || el?.closest("button, a"))) return;
      e.preventDefault();
      playerRef.current?.toggle();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [audioSrc]);


  const [tab, setTab] = useState<"minutes" | "transcript" | "translations" | "note">("transcript");
  // Show the line that the recording was opened for (#38), once. A click on the open recording in the
  // sidebar comes without a line and changes nothing.
  const [openedLine] = useState(line);
  const [outlinedIdx, setOutlinedIdx] = useState(line);
  // The words searched for in the history (#614), also used once.
  const [openedFind] = useState(find);
  const [openedNote] = useState(note);
  useEffect(() => {
    if (loading || openedLine === undefined) return;
    scrollRef.current?.querySelector(`[data-seg-idx="${openedLine}"]`)?.scrollIntoView({ block: "center" });
  }, [loading, openedLine]);
  // Saved live captions and translations of a recording (ADR-0048).
  const [liveRows, setLiveRows] = useState<SavedLiveCaption[] | null>(null);
  const [translationRows, setTranslationRows] = useState<SavedLiveTranslation[] | null>(null);
  // Distinguish failed reads from missing captions.
  const [liveLoadFailed, setLiveLoadFailed] = useState(false);
  const [translationLoadFailed, setTranslationLoadFailed] = useState(false);
  const [modalOpen, setModalOpen] = useState(false);
  // Generate locally without confirmation.
  const [generating, setGenerating] = useState<string | null>(null);
  const [genProgress, setGenProgress] = useState<Progress | null>(null);
  // Keep errors visible in Minutes after the toast disappears.
  const [genError, setGenError] = useState<string | null>(null);
  // App remounts this view per recording ID.
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    const close = markDetailOpen(id);
    // Names, to-dos and lines may be corrected here.
    const left = recordingOpened(id);
    // onCreated only calls setDetail, so the closure from this render stays correct.
    const stopRestored = onSummaryRestored(id, (summary) => onCreated(summary));
    return () => {
      alive.current = false;
      close();
      stopRestored();
      left();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  // Ignore progress from other recordings.
  useSummarizeProgress((p) => {
    if (p.recording_id === id) setGenProgress(p);
  });
  // Refresh when earlier jobs finish so the queue label clears.
  const oldestInflight = useSyncExternalStore(subscribeInflight, () => isOldestInflight(id));
  const inflight = useSyncExternalStore(subscribeInflight, () => inflightSummary(id));
  const [presetTemplate, setPresetTemplate] = useState("minutes");
  const [askOpen, setAskOpen] = useState(false);
  const [confirmDel, setConfirmDel] = useState(false);
  const [deleting, setDeleting] = useState(false);
  // Edit title inline.
  const [editingTitle, setEditingTitle] = useState(false);
  useUnsavedText(editingTitle);
  const [titleValue, setTitleValue] = useState("");
  const [generatingTitle, setGeneratingTitle] = useState(false);
  const [confirmCloudTitle, setConfirmCloudTitle] = useState(false);
  const [savingTitle, setSavingTitle] = useState(false);

  // Active background job (ADR-0024).
  const [job, setJob] = useState<Job | null>(null);
  const [jobProgress, setJobProgress] = useState<{ done: number; total: number | null }>({
    done: 0,
    total: null,
  });
  // Use the home speaker preference for later transcription too (default on).
  const [transcribeDiarize, setTranscribeDiarizeState] = useState(getDiarizePref);
  const setTranscribeDiarize = (on: boolean) => {
    setTranscribeDiarizeState(on);
    setDiarizePref(on);
  };
  const [canceling, setCanceling] = useState(false);
  const [confirmCancel, setConfirmCancel] = useState(false);
  const [starting, setStarting] = useState(false);
  const processing = job?.status === "pending" || job?.status === "running";
  useEffect(() => {
    if (searchOpen || playing) setOutlinedIdx(undefined);
  }, [searchOpen, playing]);
  // Show failures here to avoid duplicate toasts.
  useEffect(() => {
    setShownJob(job?.id ?? null);
    return () => setShownJob(null);
  }, [job?.id]);
  const jobFailed = job?.status === "failed";
  // Exclude pending and queued jobs from active work.
  const jobActive = job?.status === "running" && job.stage !== "queued";
  // Refresh elapsed time and ETA every second during processing.
  const [nowMs, setNowMs] = useState(0);

  // Open the modal with the requested template.
  const openModal = (templateId: string) => {
    // A summary sends the transcript and speakers the view holds now; while a job is
    // rewriting them (Issue #102) the result would describe the old speakers.
    // Block generation from unsaved edits (#320).
    if (processing || editLock) return;
    setPresetTemplate(templateId);
    setModalOpen(true);
  };

  // Start local generation inline with progress by the heading. Confirm cloud requests.
  const startingSummary = useRef(false);
  const makeSummary = async (templateId: string) => {
    if (processing || generating || editLock || startingSummary.current || !detail) return;
    startingSummary.current = true;
    setGenerating(templateId);
    let engine: Settings["engine"] = "cloud";
    try {
      engine = (await getSettings()).engine;
    } catch {
      // Require confirmation when settings cannot be read.
    }
    startingSummary.current = false;
    // Automatic minutes started meanwhile, and the view shows them (#603). A second run would replace them.
    if (inflightSummary(id)) {
      stopBeforeStart.current = false;
      return;
    }
    // Stop was pressed while reading settings. Do not start.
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
        // Offer temporary Undo after regeneration or Open from another view (#223).
        if (isDetailOpen(forId))
          toast(
            message,
            "success",
            replacing && saved.undo ? { label: t.detail.page.undo, onClick: () => void undoRedo(forId, templateId, saved.summary_id, label) } : undefined,
          );
        else toast(message, "success", { label: t.job.open, onClick: () => navigate({ view: "detail", id: forId }) });
      },
      // Cancellation silently preserves prior content.
      (e) => {
        if (!isSummarizeCancelled(e)) toast(translateError(e, t), "error");
      },
    );
  };

  // Restore the previous version in any open view or on next load. Only undo the notified summaryId
  // so later regenerations survive (#287). None has several possible causes.
  const undoRedo = async (forId: string, templateId: string, summaryId: number, label: string) => {
    try {
      const previous = await restorePreviousSummary(forId, templateId, summaryId);
      if (!previous) {
        toast(t.detail.page.notUndone(label), "info");
        return;
      }
      summaryRestored(forId, previous);
      recordingChanged(forId, true);
      toast(t.detail.page.undone(label), "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    }
  };

  // Stop local generation (#223).
  const stopBeforeStart = useRef(false);
  const stopSummary = () => {
    if (startingSummary.current) stopBeforeStart.current = true;
    else void cancelSummarize(id).catch(() => {});
  };

  // Restore progress when starting or returning.
  const followed = useRef<InflightSummary | null>(null);
  const follow = (entry: InflightSummary) => {
    followed.current = entry;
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

  // Choose a speaker for one turn from its chip (#19).
  const [fixingSeg, setFixingSeg] = useState<Segment | null>(null);
  // Anchor the menu near the clicked chip in content coordinates.
  const [fixAt, setFixAt] = useState<{ top: number; left: number } | null>(null);
  // Only one segment can be edited at once (#308). `lineDrafts` keeps the typed text when the recording is left.
  const [lineEdit, setLineEdit] = useState<{ idx: number; before: string; draft: string; saving: boolean } | null>(null);
  // Minutes being corrected by hand (#591). `summaryDrafts` keeps the typed text when the recording is left.
  const [summaryEdit, setSummaryEdit] = useState<{ templateId: string; before: string; draft: string; saving: boolean } | null>(null);
  // Only one thing is edited at a time. The text says what to finish first.
  // Also when it began before the page was opened again.
  const removing = useSyncExternalStore(watchRemoving, () => isRemoving(id));
  const editLock = removing ? t.detail.needsJobDone : lineEdit ? t.detail.finishLineEdit : summaryEdit ? t.detail.finishSummaryEdit : undefined;
  const [naming, setNaming] = useState(false);
  const [participantsOpen, setParticipantsOpen] = useState(false);
  const editing = editLock !== undefined || naming || participantsOpen || cut !== null;
  useEffect(() => (editing ? markEditing(id) : undefined), [editing, id]);
  // Close edits when processing starts elsewhere.
  useEffect(() => {
    if (processing || generating) setLineEdit(null);
  }, [processing, generating]);
  const openLine = useCallback(
    (seg: Segment | null) => {
      dropLineDraft(id);
      setLineEdit(seg ? { idx: seg.idx, before: seg.text, draft: seg.text, saving: false } : null);
    },
    [id],
  );
  const setLineDraft = useCallback(
    (draft: string) => {
      if (!lineEdit) return;
      keepLineDraft(id, { ...lineEdit, draft });
      setLineEdit({ ...lineEdit, draft });
    },
    [id, lineEdit],
  );
  const contentRef = useRef<HTMLDivElement>(null);
  const fixRef = useRef<HTMLDivElement>(null);
  const openFix = useCallback((seg: Segment) => {
    const box = contentRef.current;
    const chip = box
      ?.querySelector<HTMLElement>(`[data-seg-idx="${seg.idx}"]`)
      ?.querySelector<HTMLElement>("[data-speaker]");
    if (!box || !chip) return;
    const b = box.getBoundingClientRect();
    const c = chip.getBoundingClientRect();
    // Keep the popover (200px) inside the column for a speaker on the right.
    setFixAt({ top: c.bottom - b.top + 4, left: Math.min(c.left - b.left, b.width - 200 - 24) });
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

  // Refresh transcript, speakers and audio without resetting tabs.
  const reloadDetail = useCallback(() => {
    // Clear stale segment selections after refetch.
    setFixingSeg(null);
    setLineEdit(null);
    closeOffer();
    getRecording(id)
      .then((d) => {
        if (d) {
          setDetail(d);
          // Another transcript has other lines.
          setOutlinedIdx(undefined);
          // After a failed removal the lines are the same, and the user can try again.
          if (!sameLines(linesNow.current ?? [], d.transcript.segments)) setCut(null);
          setJob(d.active_job ?? null);
        }
      })
      .catch(() => {
        /* Keep existing content on refresh failure. */
      });
    readAudio();
  }, [id, closeOffer, readAudio]);

  useEffect(
    () =>
      onPassageSettled(id, (removed) => {
        if (removed) {
          // At once: the lines have other numbers now, and reading them again can fail.
          setDetail((d) => d && { ...d, transcript: { ...d.transcript, segments: withoutPassage(d.transcript.segments, removed) } });
          setCut(null);
        }
        setCutsDone((n) => n + 1);
        reloadDetail();
      }),
    [id, reloadDetail],
  );

  // Reconcile jobs missed between fetching details and subscribing.
  const reconcileActiveJob = useCallback(
    (jobId: string) => {
      listJobs()
        .then((jobs) => {
          const mine = jobs.find((j) => j.id === jobId);
          // A job absent from the active and failed list has finished.
          if (!mine) reloadDetail();
          else setJob(mine);
        })
        .catch(() => {});
    },
    [reloadDetail],
  );

  // Listen only for this recording's job://update events.
  useJobUpdate((u) => {
    if (u.recording_id !== id) return;
    // Refresh generated titles without showing busy state (#4).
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
    // The translation hook handles transcript translation (ADR-0062).
    if (u.kind === TRANSLATE_JOB_KIND) return;
    // Clear stop state on every outcome, including completion or failure during cancellation.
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
      // Update stage and progress for pending and running jobs.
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

  // Tick once per second for elapsed time and ETA.
  useEffect(() => {
    if (!jobActive || !job) {
      setNowMs(0);
      return;
    }
    markJobStart(job.id); // Seed idempotently if App missed it.
    const tick = () => setNowMs(Date.now());
    tick();
    const h = window.setInterval(tick, 1000);
    return () => window.clearInterval(h);
  }, [jobActive, job?.id, job?.stage]);

  // Derive elapsed time and ETA from stored anchors.
  const jobStart = jobActive && job ? getJobStart(job.id) : undefined;
  const elapsedSec = jobStart && nowMs ? Math.max(0, Math.floor((nowMs - jobStart) / 1000)) : 0;
  // Only estimate time when progress includes a total.
  const pctFrac = jobProgress.total ? jobProgress.done / jobProgress.total : 0;
  const stageStart = jobActive && job?.stage ? getStageStart(job.id, job.stage) : undefined;
  const etaMin =
    stageStart && nowMs && pctFrac > 0.05 && pctFrac < 1
      ? Math.max(1, Math.ceil((((nowMs - stageStart) / 1000) * (1 - pctFrac)) / pctFrac / 60))
      : null;

  // Queue first transcription or a rerun.
  const startTranscribe = async () => {
    if (starting || processing || editLock) return;
    setStarting(true);
    try {
      const res = await transcribeRecording(id, transcribeDiarize);
      // transcribe_recording always queues a job.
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

  // Queue speaker separation or a rerun.
  const startDiarize = async () => {
    if (starting || processing || generating || editLock || startingSummary.current) return;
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

  // Cancel queued work.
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

  // Map stage keys to localized labels with a fallback.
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
    // Always clear corrections when switching recordings.
    setFixingSeg(null);
    setLineEdit(null);
    setSummaryEdit(null);
    setAudioSrc(null);
    setAudio(null);
    setAudioError(null);
    setAudioToDelete(null);
    setCut(null);
    setJob(null);
    setJobProgress({ done: 0, total: null });
    // Reset local selection without changing the saved preference.
    setTranscribeDiarizeState(getDiarizePref());
    // Load playback URLs independently of the main view.
    readAudio();
    getRecording(id)
      .then((d) => {
        if (cancelled) return;
        if (!d) {
          navigate({ view: "history" });
          return;
        }
        setDetail(d);
        // Go on with a correction that was open when this recording was left.
        const kept = summaryDraft(id);
        if (kept && findSummary(d.summaries, kept.templateId)) setSummaryEdit({ ...kept, saving: false });
        const line = lineDraft(id, d.transcript.segments);
        if (line) setLineEdit({ ...line, saving: false });
        // Prefer Minutes for existing or pending summaries. Otherwise show Transcript.
        // Words found in a line open the search, which goes to the first match.
        const found = openedFind !== undefined && linesWith(d.transcript.segments, openedFind).length > 0;
        if (found) {
          setQuery(openedFind);
          setSearchOpen(true);
          // Playback from the start must not scroll away from the match.
          setFollowing(false);
        }
        if (openedNote && !found && !line) setTab("note");
        else setTab(!found && !line && openedLine === undefined && (d.summaries.length > 0 || inflightSummary(id)) ? "minutes" : "transcript");
        setLoading(false);
        // Reconcile active_job once for missed events.
        if (d.active_job) {
          setJob(d.active_job);
          reconcileActiveJob(d.active_job.id);
        }
      })
      .catch((e) => {
        if (cancelled) return;
        // Translate error keys at render time to follow language changes.
        setError(String(e));
        setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [id, openedLine, openedFind, openedNote, navigate, reconcileActiveJob]);

  // Load saved live data without blocking details. An imported file has none.
  const isLive = detail?.recording.id === id && detail.recording.source_type !== "file";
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
  }, [id, isLive, cutsDone]);

  // Replace summaries by template. Restore ongoing generation after the ID reset, and show one that was
  // started without this view (#603).
  useEffect(() => {
    if (inflight && inflight !== followed.current) follow(inflight);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- Only a new run counts.
  }, [id, inflight]);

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
    // Reject stale details just after navigation.
    //
    // Keep setFixingSeg(null) on ID change. Once detail and id both point to the new recording, this
    // check cannot detect a stale modal without storing its recording ID. Close on every selection.
    setFixingSeg(null);
    if (!detail || detail.recording.id !== id) {
      // Log unexpected branches so failures remain visible.
      console.warn("[mojiroku] Canceled correction because the recording ID changed", {
        expected: id,
        got: detail?.recording.id,
      });
      return;
    }
    let changed: boolean;
    let removed: string | null;
    try {
      // changed is false when selecting the same speaker.
      ({ changed, removed_speaker_id: removed } = await setSegmentSpeaker(id, segIdx, speakerId));
    } catch (e) {
      toast(translateError(e, t), "error");
      return;
    }
    if (!alive.current) recordingChanged(id);
    if (!changed) {
      // Preserve summary freshness for unchanged speakers.
      toast(t.composite.speakerUnchanged, "info");
      return;
    }
    // Patch local state without refetching.
    setDetail((prev) =>
      prev && prev.recording.id === id
        ? {
            ...prev,
            // Remove chips when the core deletes empty split speakers.
            speakers: removed ? (prev.speakers ?? []).filter((x) => x.id !== removed) : prev.speakers,
            transcript: {
              ...prev.transcript,
              segments: prev.transcript.segments.map((x) =>
                x.idx === segIdx ? { ...x, speaker_id: speakerId } : x,
              ),
            },
            // Mirror the core's stale summary flags.
            summaries: prev.summaries.map((x) => ({ ...x, stale: true })),
          }
        : prev,
    );
    toast(t.composite.speakerFixed, "success");
  };

  // Split the turn into a new speaker in the core (#226).
  const fixSegmentToNewSpeaker = async (segIdx: number) => {
    setFixingSeg(null);
    if (!detail || detail.recording.id !== id) return;
    let created: Speaker;
    try {
      created = await setSegmentNewSpeaker(id, segIdx);
      if (!alive.current) recordingChanged(id);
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

  // Keep memoized row edit handlers stable during playback (#308).
  const saveSegmentText = useCallback(
    async (seg: Segment, text: string) => {
      const mark = (saving: boolean) => setLineEdit((cur) => (cur?.idx === seg.idx ? { ...cur, saving } : cur));
      mark(true);
      let changed: boolean;
      try {
        changed = await updateSegmentText(id, seg.idx, text);
        if (!alive.current) recordingChanged(id);
      } catch (e) {
        mark(false);
        toast(translateError(e, t), "error");
        return;
      }
      dropLineDraft(id);
      setLineEdit((cur) => (cur?.idx === seg.idx ? null : cur));
      // Identical edits leave summaries fresh.
      if (!changed) return;
      const saved = normalizeSegmentText(text);
      void offerTerms(seg.idx, (known) => newTerms(seg.text, saved, known));
      // Recheck the recording ID after awaiting.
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
    [id, t, toast, offerTerms],
  );

  // An Undo from an earlier toast or a new speaker name can replace the saved minutes while they are open.
  // Go on from the text saved now, or every save would be refused. Typed text stays.
  const savedContent = summaryEdit && detail ? findSummary(detail.summaries, summaryEdit.templateId)?.content : undefined;
  useEffect(() => {
    if (savedContent === undefined) return;
    setSummaryEdit((cur) => cur && { ...cur, before: savedContent, draft: cur.draft === cur.before ? savedContent : cur.draft });
  }, [savedContent]);

  const typeSummary = (draft: string) => {
    if (!summaryEdit) return;
    keepSummaryDraft(id, { ...summaryEdit, draft });
    setSummaryEdit({ ...summaryEdit, draft });
  };
  const closeSummaryEdit = () => {
    dropSummaryDraft(id);
    setSummaryEdit(null);
  };

  const saveSummaryEdit = async () => {
    if (!summaryEdit || summaryEdit.saving) return;
    const { templateId, before, draft } = summaryEdit;
    // Nothing to store, and an Undo would go back to a version before this one.
    if (draft === before) {
      closeSummaryEdit();
      return;
    }
    setSummaryEdit({ ...summaryEdit, saving: true });
    try {
      const saved = await editSummary(id, templateId, before, draft);
      // Also reaches a view that was opened again meanwhile.
      summaryRestored(id, saved);
      recordingChanged(id, true);
      closeSummaryEdit();
      const label = templateLabel(templateId);
      toast(
        t.detail.page.edited(label),
        "success",
        saved.undo ? { label: t.detail.page.undo, onClick: () => void undoRedo(id, templateId, saved.summary_id, label) } : undefined,
      );
    } catch (e) {
      setSummaryEdit((cur) => cur && { ...cur, saving: false });
      toast(translateError(e, t), "error");
    }
  };

  // Toggle tasks optimistically (#336).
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

  // The core puts a new name into the saved minutes, or marks them out of date (#551), so they are read
  // again: not while a to-do is being saved, and once more after a summary that is being made. Joining two
  // speakers (#606) also changes the speakers and the lines. The tab and an open line stay as they are.
  const [renames, setRenames] = useState(0);
  useEffect(() => {
    if (renames === 0 || pendingTodos.size > 0) return;
    let active = true;
    getRecording(id)
      .then((d) => {
        if (!active) return;
        setDetail((cur) =>
          d && cur?.recording.id === d.recording.id
            ? { ...cur, speakers: d.speakers, transcript: d.transcript, summaries: d.summaries }
            : cur,
        );
        if (!generating) setRenames(0);
      })
      .catch((e) => {
        // `renames` stays, so the next to-do that is ticked reads them again.
        if (active) toast(translateError(e, t), "error");
      });
    return () => {
      active = false;
    };
  }, [renames, generating, pendingTodos, id, t, toast]);

  const onRenamed = (speakerId: string, displayName: string | null) => {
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
    setRenames((n) => n + 1);
  };

  // The screen shows the join even when the recording cannot be read again.
  const onJoined = (from: string, into: string) => {
    setDetail((prev) =>
      prev
        ? {
            ...prev,
            speakers: prev.speakers?.filter((s) => s.id !== from),
            transcript: {
              ...prev.transcript,
              segments: prev.transcript.segments.map((x) => (x.speaker_id === from ? { ...x, speaker_id: into } : x)),
            },
            // Mirror the core's stale summary flags.
            summaries: prev.summaries.map((x) => ({ ...x, stale: true })),
          }
        : prev,
    );
    setRenames((n) => n + 1);
  };

  // The screen shows replaced lines (#621) in the same way, also in a line that is open and not typed in.
  useEffect(
    () =>
      onLinesReplaced((changed, edits) => {
        if (changed !== id) return;
        closeOffer();
        const texts = new Map(edits.map((e) => [e.idx, normalizeSegmentText(e.after)]));
        setDetail((prev) =>
          prev && prev.recording.id === id
            ? {
                ...prev,
                transcript: {
                  ...prev.transcript,
                  segments: prev.transcript.segments.map((x) => ({ ...x, text: texts.get(x.idx) ?? x.text })),
                },
                summaries: prev.summaries.map((x) => ({ ...x, stale: true })),
              }
            : prev,
        );
        setLineEdit((cur) => {
          const edit = edits.find((e) => e.idx === cur?.idx);
          if (!cur || !edit) return cur;
          const after = normalizeSegmentText(edit.after);
          return { ...cur, before: after, draft: normalizeSegmentText(edit.before) === cur.draft ? after : cur.draft };
        });
        setRenames((n) => n + 1);
      }),
    [id, closeOffer],
  );

  // Confirm deletion, return to history and refresh recents.
  const onDelete = async () => {
    setDeleting(true);
    try {
      await deleteRecording(id);
      forgetRecording(id);
      refreshRecents();
      toast(t.history.deleted, "success");
      navigate({ view: "history" });
    } catch (e) {
      toast(translateError(e, t), "error");
      setDeleting(false);
      // A part of the audio can be gone, and a job that needed it was stopped.
      if (processing) {
        reloadDetail();
        refreshRecents();
      } else readAudio();
    }
  };

  // Start with the raw title.
  const beginEditTitle = () => {
    if (generatingTitle) return; // Avoid racing manual edits with generation.
    setTitleValue(detail?.recording.title ?? "");
    setEditingTitle(true);
  };

  // Confirm cloud use before generating titles from transcripts (#4).
  const requestGenerateTitle = async () => {
    if (generatingTitle) return;
    let engine: string = "cloud";
    try {
      engine = (await getSettings()).engine;
    } catch {
      // Require confirmation if settings are unavailable.
    }
    if (engine === "cloud") setConfirmCloudTitle(true);
    else void runGenerateTitle();
  };
  const runGenerateTitle = async () => {
    setConfirmCloudTitle(false);
    setGeneratingTitle(true);
    try {
      const next = await generateTitle(id);
      if (!alive.current) recordingChanged(id); // the user left the page meanwhile
      setDetail((d) => (d ? { ...d, recording: { ...d.recording, title: next } } : d));
      refreshRecents();
      toast(t.history.titleGenerated, "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setGeneratingTitle(false);
    }
  };

  // Blank titles become Untitled. Refresh details and sidebar.
  const saveTitle = async () => {
    if (savingTitle) return;
    setSavingTitle(true);
    try {
      await renameRecording(id, titleValue);
      if (!alive.current) recordingChanged(id);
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
  // Binary search the playing line. Skip highlighting before playback.
  const activeIdx =
    audioSrc && (playing || playMs > 0) ? segmentAt(detail.transcript.segments, playMs) : null;
  // Require an idle recording with a transcript (#107).
  const canSummarize = hasTranscript && !processing;
  // Hide follow-up actions during processing (ADR-0024).
  const canTranscribe = !processing && !hasTranscript;
  /** Its files are known to be gone. */
  const lacksAudio = (work: "transcribe" | "diarize") => !!audio && !audioServes(work, rec.source_type, audio);
  const canDiarize =
    !processing && !lacksAudio("diarize") && hasTranscript && speakers.length === 0 && !isMeetingSource(rec.source_type);
  // Existing speakers can be re-analysed, including meetings (remote track only; Issue #102).
  // A meeting with no speaker rows (its earlier run found no remote turns) can also retry.
  const canRediarize =
    !processing && !lacksAudio("diarize") && hasTranscript && (speakers.length > 0 || isMeetingSource(rec.source_type));
  const queued = !!job && (job.status === "pending" || job.stage === "queued");
  const jobKind = job?.kind === "diarize" ? "diarize" : "transcribe";
  const pct = jobProgress.total
    ? Math.min(100, Math.round((jobProgress.done / jobProgress.total) * 100))
    : null;
  // Show stage, percentage, elapsed time and ETA.
  const jobDetail = [
    queued ? null : stageLabel(job?.stage ?? null),
    pct != null ? `${pct}%` : null,
    jobActive ? `${t.job.elapsed} ${formatDuration(elapsedSec * 1000)}` : null,
    etaMin != null ? t.job.remaining(etaMin) : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const page = t.detail.page;
  const termOffer = (className: string) =>
    offer?.terms.length ? (
      <TermOffer
        className={className}
        terms={offer.terms}
        onAdded={(term) => setOffer((cur) => cur && { ...cur, terms: cur.terms.filter((other) => other !== term) })}
        onClose={closeOffer}
      />
    ) : null;
  // Short status for queued, downloading or generating.
  const genLabel = (doing: string) => {
    const tm = t.detail.templateModal;
    // Show queued while earlier recordings are generating.
    if (!oldestInflight) return tm.progressQueued;
    if (genProgress?.stage === "queued") return tm.progressQueued;
    if (genProgress?.stage === "download_llm" && genProgress.total)
      return tm.progressDownload(Math.round((genProgress.done / genProgress.total) * 100));
    return doing;
  };
  const summaries = detail.summaries;
  // Order summaries, minutes and tasks before other templates.
  const ORDER = ["summary", "minutes", "action_items"];
  const sections = [...summaries].sort(
    (x, y) =>
      (ORDER.indexOf(x.template_id) + 1 || 99) - (ORDER.indexOf(y.template_id) + 1 || 99),
  );
  const hasMinutes = !!findSummary(summaries, "minutes");
  // Track unused custom templates and ongoing generation.
  const freeCustoms = (customTemplates ?? []).filter((c) => !findSummary(summaries, c.id));
  const newCustom = generating && !isBuiltin(generating) && !findSummary(summaries, generating) ? generating : null;
  const showTranslations = !!translationRows?.length;
  // The question before a removal has to say which of them go. A translation without its caption has no time.
  const captionIds = new Set(liveRows?.map((row) => row.caption_id));
  const noTimes = liveRows?.filter((row) => row.start_ms === null || row.end_ms === null).length ?? 0;
  const noCaption = !!translationRows?.some((row) => !captionIds.has(row.source_id));
  const captionsGo = !noTimes && !noCaption ? undefined : noTimes === (liveRows?.length ?? 0) ? "all" : "some";
  const liveUnread = !isLive
    ? undefined
    : liveLoadFailed
      ? t.detail.liveTranscript.failed
      : translationLoadFailed
        ? t.meeting.translation.savedFailed
        : !liveRows || !translationRows
          ? t.common.loading
          : undefined;
  const draftRows = !hasTranscript && liveRows?.length ? liveRows : null;
  // Captions saved before v16 have no track, so they have no sides.
  const draftSides = isMeetingSource(rec.source_type) && !!draftRows?.some((row) => row.track);
  // Keep a text readable while a job runs: the status is a bar above it.
  const textShown = hasTranscript || (!!draftRows && tab === "transcript");
  const stopJob = () => (job?.status === "pending" ? void onCancelJob() : setConfirmCancel(true));
  const listenTo = (speakerId: string) => {
    const seg = detail.transcript.segments.find((x) => x.speaker_id === speakerId);
    if (seg) seekToSegment(seg);
  };

  const askDeleteAudio = async () => {
    try {
      const bytes = (await listRecordingAudio()).find((a) => a.recordingId === id)?.bytes ?? 0;
      setAudioToDelete({ id, name: title, bytes, hasTranscript });
    } catch (e) {
      toast(translateError(e, t), "error");
    }
  };

  const moreItems: MoreMenuItem[] = [
    { label: t.history.rename, onSelect: beginEditTitle, disabled: generatingTitle },
    ...(hasTranscript && !processing
      ? [{ label: t.history.generateTitle, onSelect: () => void requestGenerateTitle(), disabled: generatingTitle }]
      : []),
    // Lock speaker changes while writing minutes.
    ...(canRediarize
      ? [
          {
            label: page.rediarize,
            onSelect: () => void startDiarize(),
            disabled: starting || generating !== null || !!editLock,
            title: editLock,
          },
        ]
      : []),
    ...(hasAudioFile && hasTranscript && !processing
      ? [{ label: t.audioStorage.delete, onSelect: () => void askDeleteAudio(), disabled: starting }]
      : []),
    ...(audio && hasTranscript && !processing
      ? [
          {
            label: t.passage.start,
            onSelect: () => {
              setTab("transcript");
              closeSearch();
              setCut("empty");
            },
            disabled: !audio.canCut || starting || generating !== null || !!editLock,
            title: !audio.canCut ? t.passage.noFormat : editLock,
          },
        ]
      : []),
    { label: t.common.delete, onSelect: () => setConfirmDel(true), danger: true },
  ];

  // Center job status when there is no text to read.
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
      {!lacksAudio(jobKind) && (
        <button
          onClick={() => void (job.kind === "diarize" ? startDiarize() : startTranscribe())}
          disabled={starting}
          className="mt-2 h-8 rounded-ctl border border-border-3 px-4 text-[12px] font-medium text-body transition-colors hover:bg-hover disabled:opacity-50"
        >
          {page.retry}
        </button>
      )}
    </div>
  ) : null;

  const transcribeButton = lacksAudio("transcribe") ? (
    <span className="text-[12px] text-muted">
      {hasAudioFile ? translateError("error.job.no_pertrack", t) : t.detail.share.audioMissing}
    </span>
  ) : (
    <button
      onClick={() => void startTranscribe()}
      disabled={starting}
      className="inline-flex h-9 items-center justify-center gap-1.5 rounded-ctl bg-brand px-4 text-[13px] font-semibold text-on-brand transition-[filter] hover:brightness-110 disabled:opacity-50"
    >
      {starting && <Spinner size={13} />}
      {page.transcribe}
    </button>
  );
  const diarizeChoice = (
    <label className="flex items-center gap-2 text-[12px] text-sub">
      <Toggle checked={transcribeDiarize} onChange={setTranscribeDiarize} label={page.alsoDiarize} />
      {page.alsoDiarize}
    </label>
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
                <span className="shrink-0">{formatRecordingSpan(rec, lang)}</span>
                <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-border-2 bg-surface-2 px-2 py-0.5 text-[11px] text-sub tnum">
                  <ClockIcon size={11} />
                  {formatDurationHuman(rec.duration_ms, lang)}
                </span>
                {speakers.length > 0 && (
                  <>
                    <span className="h-3.5 w-px shrink-0 bg-border-3" aria-hidden="true" />
                    {/* Lock names during speaker detection because it replaces them. */}
                    <div inert={processing} className={cx("min-w-0", processing && "opacity-60")}>
                      <SpeakerChips
                        speakers={speakers}
                        recordingId={id}
                        onRenamed={onRenamed}
                        onJoined={onJoined}
                        onNaming={setNaming}
                        onListen={audioSrc ? listenTo : undefined}
                        // A new name changes the saved minutes, so an open correction could not be saved.
                        locked={generating !== null || summaryEdit !== null}
                      />
                    </div>
                  </>
                )}
                <ParticipantsButton key={id} recordingId={id} locked={generating !== null} onOpen={setParticipantsOpen} />
                <TagsButton key={`tags-${id}`} recordingId={id} />
                {canDiarize && (
                  <button
                    onClick={() => void startDiarize()}
                    disabled={starting || !!editLock}
                    title={editLock ?? t.detail.runDiarizeDesc}
                    className="inline-flex h-6 shrink-0 items-center gap-1 rounded-md border border-border-3 px-2 text-[11px] text-sub transition-colors hover:bg-hover hover:text-ink disabled:opacity-50"
                  >
                    {starting && <Spinner size={11} />}
                    {page.diarize}
                  </button>
                )}
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              {/* Allow questions whenever a transcript exists (#37, #423). */}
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
        // Stop following on manual scroll only.
        onScroll={() => {
          if (playing && Date.now() > autoScrollUntil.current) setFollowing(false);
        }}
      >
        <div ref={contentRef} className="relative mx-auto w-full max-w-[720px] px-6 pb-6">
          {/* Show translation only for meetings translated live. */}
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
            <TabButton active={tab === "note"} onClick={() => setTab("note")}>
              {t.note.label}
            </TabButton>
            {hasTranscript && tab === "transcript" && (
              <button
                onClick={() => {
                  setSearchOpen(true);
                  requestAnimationFrame(() => searchInputRef.current?.focus());
                }}
                aria-label={t.detail.find.open}
                title={`${t.detail.find.open}（${isWindows ? "Ctrl+F" : "⌘F"}）`}
                className="ml-auto mb-1 rounded-tag p-1.5 text-muted transition-colors hover:bg-hover hover:text-ink"
              >
                <SearchIcon size={14} />
              </button>
            )}
          </div>

          {/* Keep existing text visible during reruns and failures. */}
          {textShown && processing && job && (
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
          {textShown && jobFailed && job && (
            <div role="alert" className="mb-4 flex items-center justify-between gap-3 rounded-card border border-red/40 bg-red/8 px-4 py-3">
              <span className="text-[13px] text-red-light">
                {page.failed[jobKind]}
                {job.error ? `: ${translateError(job.error, t)}` : ""}
              </span>
              {!lacksAudio(jobKind) && (
                <button
                  onClick={() => void (job.kind === "diarize" ? startDiarize() : startTranscribe())}
                  disabled={starting || !!editLock}
                  title={editLock}
                  className="h-8 shrink-0 rounded-ctl border border-red/40 px-3 text-[12px] font-medium text-red-light transition-colors hover:bg-red/12 disabled:opacity-50"
                >
                  {page.retry}
                </button>
              )}
            </div>
          )}

          {audioError && (
            <p role="alert" className="mb-4 rounded-card border border-amber/35 bg-amber/8 px-4 py-3 text-[13px] text-sub">
              {translateError(audioError, t)}
            </p>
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
                      {/* Warn about stale summaries after speaker changes (ADR-0024). */}
                      {s.stale && (
                        <span
                          title={t.detail.summaryStaleTitle}
                          className="shrink-0 rounded-full bg-amber/15 px-2 py-0.5 text-[11px] font-medium text-amber"
                        >
                          {t.detail.summaryStale}
                        </span>
                      )}
                    </span>
                    <button
                      onClick={() =>
                        setSummaryEdit({ templateId: s.template_id, before: s.content, draft: s.content, saving: false })
                      }
                      disabled={processing || starting || generating !== null || !!editLock}
                      title={editLock}
                      aria-label={`${page.edit} ${templateLabel(s.template_id)}`}
                      className="ml-auto mr-1 inline-flex shrink-0 items-center gap-1 text-[12px] text-dim transition-colors hover:text-sub disabled:opacity-50"
                    >
                      <PencilIcon size={13} />
                      {page.edit}
                    </button>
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
                      // Disable regeneration for missing or unreadable templates.
                      <button
                        onClick={() => void makeSummary(s.template_id)}
                        disabled={
                          !canSummarize ||
                          generating !== null ||
                          !!editLock ||
                          (templatesLoading && !isBuiltin(s.template_id))
                        }
                        title={editLock}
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
                      if (summaryEdit?.templateId === s.template_id)
                        return (
                          <SummaryEditor
                            label={`${page.edit} ${templateLabel(s.template_id)}`}
                            draft={summaryEdit.draft}
                            changed={summaryEdit.draft !== summaryEdit.before}
                            saving={summaryEdit.saving}
                            onDraft={typeSummary}
                            onSave={() => void saveSummaryEdit()}
                            onCancel={closeSummaryEdit}
                          />
                        );
                      const body = withoutLeadHeading(s.content, s.template_id);
                      // Render tasks as checkboxes (#222). Keep the original text if any
                      // continuation or + bullet would be lost.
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
                  {/* Append tasks for older minutes without a heading. */}
                  {summaryEdit?.templateId !== s.template_id && s.action_items.length > 0 && !splitTodoSection(withoutLeadHeading(s.content, s.template_id)) && (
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
                        disabled={generating !== null || !!editLock}
                        title={editLock}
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
              {/* Generate from a custom template (#324). */}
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
                      disabled={generating !== null || !!editLock}
                      width={240}
                      items={freeCustoms.map((c) => ({
                        key: c.id,
                        label: c.name,
                        onSelect: () => void makeSummary(c.id),
                        disabled: generating !== null || !!editLock,
                      }))}
                    >
                      <SparklesIcon size={14} />
                      {t.detail.createFromTemplate}
                    </MoreMenu>
                  )}
                </div>
              )}
              {/* Offer a series digest for repeated titles (#431). */}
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
          ) : tab === "note" ? (
            <NoteTab key={id} recordingId={id} playMs={flowPlay.playMs} onSeek={seekMinutes} />
          ) : tab === "translations" && translationRows ? (
            <SavedTranslationRows rows={translationRows} />
          ) : hasTranscript ? (
            <>
              {searchOpen && (
                <div className="sticky top-12 z-10 -mx-1 mb-2 flex flex-wrap items-center gap-2 rounded-ctl border border-border-2 bg-surface px-2.5 py-1.5 shadow-pop">
                  <SearchIcon size={14} className="shrink-0 text-muted" />
                  <input
                    ref={searchInputRef}
                    value={query}
                    onChange={(e) => {
                      setQuery(e.target.value);
                      setShownMatch(null);
                    }}
                    onKeyDown={(e) => {
                      const key = editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });
                      if (key === "save") {
                        e.preventDefault();
                        moveMatch(e.shiftKey ? -1 : 1);
                      } else if (key === "cancel") {
                        e.preventDefault();
                        closeSearch();
                      }
                    }}
                    placeholder={t.detail.find.placeholder}
                    aria-label={t.detail.find.placeholder}
                    className="min-w-0 flex-1 bg-transparent text-[13px] text-ink placeholder:text-dim"
                  />
                  <span className="shrink-0 font-mono text-[11px] text-muted tnum" aria-live="polite">
                    {query.trim() ? t.detail.find.count(matches.length ? matchPos + 1 : 0, matches.length) : ""}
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
                    onClick={() => setReplacement(replacement === null ? "" : null)}
                    aria-expanded={replacement !== null}
                    className="rounded-tag px-1.5 py-0.5 text-[12px] text-sub hover:bg-hover"
                  >
                    {t.detail.find.replace}
                  </button>
                  <button
                    onClick={closeSearch}
                    aria-label={t.common.close}
                    className="rounded-tag p-1 text-muted hover:bg-hover hover:text-ink"
                  >
                    <XIcon size={13} />
                  </button>
                  {replacement !== null && (
                    <ReplaceRow
                      recordingId={id}
                      segments={detail.transcript.segments}
                      query={query}
                      value={replacement}
                      locked={processing || starting || generating ? t.detail.needsJobDone : editLock}
                      onChange={setReplacement}
                      onReplaced={(edits) => void offerTerms("search", (known) => replacedTerms(edits, query, replacement, known))}
                      onClose={closeSearch}
                    />
                  )}
                  {offer?.at === "search" && termOffer("w-full border-t border-line pt-1.5")}
                </div>
              )}
              {cut && (
                <PassageBar
                  recordingId={id}
                  passage={passage}
                  complete={cut !== "empty" && cut.from !== cut.to}
                  hasAudio={hasAudioFile}
                  hasMinutes={summaries.length > 0}
                  captionsGo={captionsGo}
                  locked={processing || starting || generating ? t.detail.needsJobDone : (editLock ?? liveUnread)}
                  onClose={closeCut}
                />
              )}
              <TranscriptTranslationBar
                translation={transcriptTranslation}
                language={detail.transcript.language}
                segments={detail.transcript.segments}
              />
              {!cut && <SpeakingShare segments={detail.transcript.segments} speakers={detail.speakers} />}
              <TranscriptList
                segments={detail.transcript.segments}
                sides={isMeetingSource(rec.source_type)}
                speakers={detail.speakers}
                translate={transcriptTranslation.target ? transcriptTranslation.translationOf : undefined}
                // Handle recordings without speaker separation.
                onSpeakerClick={speakers.length > 0 && !processing && !generating && !cut && !removing ? openFix : undefined}
                activeIdx={activeIdx}
                onSeek={audioSrc ? seekToSegment : undefined}
                query={searchOpen ? query : ""}
                currentMatchIdx={currentMatchIdx ?? outlinedIdx}
                // Lock text and speaker edits during processing or generation.
                edit={
                  !processing && !generating && !starting && !cut
                    ? {
                        // No line is -1, so every line is locked while minutes are corrected or lines are removed.
                        idx: summaryEdit || removing ? -1 : (lineEdit?.idx ?? null),
                        draft: lineEdit?.draft ?? "",
                        saving: lineEdit?.saving ?? false,
                        lockedTitle: editLock ?? "",
                        onEdit: openLine,
                        onDraft: setLineDraft,
                        onSave: saveSegmentText,
                      }
                    : undefined
                }
                pick={cut ? { chosen: pickedLines, onPick: pickLine } : undefined}
                below={offer && offer.at !== "search" ? { idx: offer.at, content: termOffer("mt-2") } : undefined}
              />
            </>
          ) : draftRows ? (
            // Fall back to saved live captions until the final transcript exists.
            <div>
              {processing || jobFailed ? (
                <p className="mb-4 text-[12px] text-muted">{page.draftNote}</p>
              ) : (
                <div className="mb-4 flex items-center justify-between gap-4 rounded-card border border-amber/35 bg-amber/8 px-4 py-3">
                  <span className="text-[13px] text-sub">{page.draftNote}</span>
                  <span className="flex shrink-0 items-center gap-4">
                    {!isMeetingSource(rec.source_type) && !lacksAudio("transcribe") && diarizeChoice}
                    {transcribeButton}
                  </span>
                </div>
              )}
              <ol className={draftSides ? undefined : "divide-y divide-line"}>
                {draftRows.map((row, i) => {
                  const text = (
                    <>
                      {row.text}
                      {!row.committed && (
                        <span className="ml-2 text-[11px] text-faint">{t.detail.liveTranscript.unfinished}</span>
                      )}
                    </>
                  );
                  if (!draftSides) {
                    return (
                      <li key={row.caption_id} className="whitespace-pre-wrap py-2.5 text-[15px] leading-relaxed text-speech">
                        {text}
                      </li>
                    );
                  }
                  const own = row.track === "mic";
                  return (
                    <li key={row.caption_id} className={draftRows[i - 1]?.track === row.track ? "mt-1" : "mt-4 first:mt-0"}>
                      <SpeechBubble
                        own={own}
                        header={<span className="sr-only">{own ? t.meeting.live.self : t.meeting.live.other}</span>}
                        className="whitespace-pre-wrap text-speech"
                        aside={
                          row.start_ms !== null && (
                            <span className="shrink-0 px-1 pt-2.5 font-mono text-[11px] text-dim tnum">
                              {formatTimestamp(row.start_ms)}
                            </span>
                          )
                        }
                      >
                        {text}
                      </SpeechBubble>
                    </li>
                  );
                })}
              </ol>
            </div>
          ) : jobState ? (
            jobState
          ) : canTranscribe ? (
            <div className="flex flex-col items-center gap-3 py-16 text-center">
              <div className="text-[15px] font-semibold text-ink">{page.untranscribedTitle}</div>
              {transcribeButton}
              {!lacksAudio("transcribe") && diarizeChoice}
            </div>
          ) : (
            <EmptyState title={t.detail.noTranscriptTitle} />
          )}

          {/* Correct a single turn (#19). */}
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
              {/* Hide for the speaker's only turn.
                  Repeated splits would leave empty chips with no way to remove them. */}
              {/* Exclude the meeting owner's mic turns from reassignment. */}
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

          {/* Offer a jump back when tracking is off. */}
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

      {/* Pin playback controls only when audio exists. */}
      {audioSrc && (
        <div className="shrink-0 border-t border-line bg-surface">
          <div className="mx-auto w-full max-w-[720px] px-6 py-3">
            <AudioPlayer
              ref={playerRef}
              src={audioSrc}
              recordingId={rec.id}
              segments={detail.transcript.segments}
              fallbackDurationMs={rec.duration_ms}
              onTime={setPlayMs}
              onPlayingChange={setPlaying}
              blocked={playbackBlocked}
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
        about={{ recordingId: id, onSeek: seekMinutes }}
      />
      <DeleteAudioDialog target={audioToDelete} onSettled={readAudio} onClose={() => setAudioToDelete(null)} />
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

/** Remove a duplicate opening heading. */
/** Show task owner and deadline on the right. */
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

/** Make topic timestamps playable in minutes. */
// Show topic lengths and highlight the current topic (#397).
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
