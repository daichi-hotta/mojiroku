import { useCallback, useEffect, useRef, useState } from "react";
import { AppCtx, type DeniedMeeting, type MeetingState, type MeetingStartResult, type MicOptions, type Route, type ToastAction, type ToastKind } from "@/lib/app";
import { I18nCtx, detectLocale, dicts, resolveLocale, translateError, type Locale } from "@/i18n";
import { cx } from "@/lib/cx";
import { clearJobStart, markJobStart, markStageStart } from "@/lib/jobClock";
import { isJobShown } from "@/lib/jobFocus";
import { longRecordingAction } from "@/lib/longRecording";
import { noteIsSaved, readNote, saveNote, whenSaved, writeNote } from "@/lib/notes";
import { copyText } from "@/lib/share";
import { finishParticipants, type ParticipantList } from "@/lib/participants";
import {
  cancelMeetingRecording,
  cancelMicRecording,
  checkSystemAudioPermission,
  clearPendingMeeting,
  getPendingMeeting,
  getSettings,
  listJobs,
  listRecordingRows,
  rememberEventChoice,
  resolveCurrentEvent,
  setSettings,
  startMeetingRecording,
  startMicRecording,
  stopMeetingRecording,
  stopMicRecording,
  useJobUpdate,
  useCallOver,
  pauseRecording,
  setTrayRecording,
  useMeetingStarting,
  useTrayPause,
  useTrayRecord,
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
import { CheckIcon, XIcon } from "@/components/icons";

import { HomeView } from "@/features/home/HomeView";
import { HistoryView } from "@/features/history/HistoryView";
import { DetailView } from "@/features/detail/DetailView";
import { SettingsView } from "@/features/settings/SettingsView";
import { MeetingStartPrompt, type MeetingKind } from "@/features/meeting/MeetingStartPrompt";
import { MeetingView } from "@/features/meeting/MeetingView";
import { SpeakersView } from "@/features/speakers/SpeakersView";
import { DictationView } from "@/features/dictation/DictationView";
import { SeriesDigest } from "@/features/digest/SeriesDigest";
import { isDetailOpen } from "@/lib/inflightSummaries";
import { hasUnsavedText } from "@/lib/unsavedText";
import { useAutoMinutes } from "@/lib/useAutoMinutes";
import { useMinutesFolder } from "@/lib/minutesFolder";
import { useLiveTranslation } from "@/lib/useLiveTranslation";
import type { TranslationTarget } from "@/lib/liveTranslation";

interface ToastItem {
  id: number;
  message: string;
  kind: ToastKind;
  action?: ToastAction;
}

/**
 * The language of a new recording. Rust reads the same setting when it starts. Null when Settings
 * cannot be read: then nothing warns that it equals the translation target (#195).
 */
async function transcribeLanguage(): Promise<TranslationTarget | null> {
  try {
    return effectiveTranscribeLanguage(await getSettings());
  } catch {
    return null;
  }
}

function App() {
  const [route, setRoute] = useState<Route>({ view: "home" });
  const routeRef = useRef(route);
  routeRef.current = route;
  const [recents, setRecents] = useState<RecordingRow[]>([]);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const toastSeq = useRef(0);
  // Use the OS locale until settings.json loads.
  const [lang, setLangState] = useState<Locale>(detectLocale);
  // App sits outside the provider and needs direct dictionary access for toasts.
  const t = dicts[lang];
  // Backend capture survives navigation.
  const [meeting, setMeeting] = useState<MeetingState>({ status: "idle", startedAt: null, title: null });
  const [liveSnapshot, setLiveSnapshot] = useState<LiveSnapshot | null>(null);
  const [translationTarget, setTranslationTarget] = useState<TranslationTarget>(lang);
  const [meetingLanguage, setMeetingLanguage] = useState<TranslationTarget | null>(null);
  const translation = useLiveTranslation(meeting.status === "capturing", liveSnapshot);
  // Read current translation state inside stopMeeting despite stale closures.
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
  // Remember whether to restart translation after a failed save, even offscreen.
  const [resumeTranslation, setResumeTranslation] = useState(false);
  useMeetingLiveSnapshot((snapshot) => {
    if (meetingRef.current.status === "capturing") setLiveSnapshot(snapshot);
  });
  const meetingRef = useRef(meeting);
  meetingRef.current = meeting;
  // The ref at once, so that a late answer of an earlier call does not bring the recording back.
  // Takes the message with "Open" away that a recording has started.
  const dropStarted = useRef(() => {});
  const endMeeting = useCallback(() => {
    dropStarted.current();
    meetingRef.current = { status: "idle", startedAt: null, title: null };
    setMeeting(meetingRef.current);
  }, []);
  // Block repeated starts synchronously while waiting on permission checks.
  const startingRef = useRef(false);
  // Disable competing home cards during startup.
  const [meetingStarting, setMeetingStarting] = useState(false);

  // Pending or running recording IDs for sidebar dots (ADR-0024).
  const [activeJobIds, setActiveJobIds] = useState<Set<string>>(new Set());

  // Watch scheduler events and recover missed prompts on startup (ADR-0026).
  const [pendingMeeting, setPendingMeeting] = useState<StartingMeeting | null>(null);
  const promptBusyRef = useRef(false);
  const [promptBusy, setPromptBusy] = useState(false);
  const [silencedCount, setSilencedCount] = useState(0);
  const pendingMeetingRef = useRef(pendingMeeting);
  pendingMeetingRef.current = pendingMeeting;
  useMeetingStarting((m) => setPendingMeeting(m));
  useCallOver((id) => setPendingMeeting((cur) => (cur?.id === id ? null : cur)));
  useEffect(() => {
    // Catch notifications sent before subscription.
    getPendingMeeting()
      .then((m) => {
        if (m) setPendingMeeting(m);
      })
      .catch(() => {
        /* Scheduler may be unavailable. */
      });
  }, []);

  const refreshRecents = useCallback(() => {
    listRecordingRows()
      .then(setRecents)
      .catch(() => {
        /* Leave the sidebar empty if history is unavailable. */
      });
  }, []);

  useEffect(() => {
    refreshRecents();
  }, [refreshRecents]);

  // Show active background jobs immediately on startup.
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

  // Persist the OS locale on first launch or upgrade if language is unset.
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
        /* Keep the OS locale if reading fails. */
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  // Switch immediately and patch only language on fresh settings.
  const setLang = useCallback(async (next: Locale) => {
    setLangState(next);
    try {
      const cur = await getSettings();
      await setSettings({ ...cur, language: next });
    } catch {
      /* If saving fails, the old locale returns on restart. */
    }
  }, []);

  const navigate = useCallback((next: Route) => {
    setRoute(next);
    // Scroll content to top.
    document.getElementById("mj-main")?.scrollTo({ top: 0 });
  }, []);

  const dropToast = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const toast = useCallback((message: string, kind: ToastKind = "info", action?: ToastAction) => {
    const id = ++toastSeq.current;
    setToasts((t) => [...t, { id, message, kind, action }]);
    // Actions and errors need more time.
    if (!action?.keep) window.setTimeout(() => dropToast(id), action || kind === "error" ? 6000 : 2200);
    return () => dropToast(id);
  }, [dropToast]);
  // Read sidebar titles synchronously for completion toasts.
  const recentsRef = useRef<RecordingRow[]>([]);
  recentsRef.current = recents;

  // Handle job://update globally for toasts, recents and activity dots. DetailView only refreshes
  // its own state (ADR-0024).
  useJobUpdate((u) => {
    // Generated titles only refresh sidebar names.
    if (u.kind === TITLE_JOB_KIND) {
      if (u.status === "done") refreshRecents();
      return;
    }
    // Only details show transcript translation progress (ADR-0062).
    if (u.kind === TRANSLATE_JOB_KIND) return;
    const active = u.status === "pending" || u.status === "running";
    setActiveJobIds((prev) => {
      const next = new Set(prev);
      if (active) next.add(u.recording_id);
      else next.delete(u.recording_id);
      return next;
    });
    // Track elapsed time across screens from actual execution to completion, excluding permit waits.
    if (u.status === "running" && u.stage !== "queued") {
      markJobStart(u.job_id);
      // Start ETA at the first measurable progress to exclude model loading.
      if (u.stage && u.total != null && u.done > 0) {
        markStageStart(u.job_id, u.stage);
      }
    } else if (u.status === "done" || u.status === "failed" || u.status === "canceled") {
      clearJobStart(u.job_id);
    }
    // Reflect failures and other state changes in the sidebar.
    if (u.status === "done" || u.status === "failed" || u.status === "canceled") refreshRecents();
    if (u.status === "canceled") {
      toast(t.job.canceledToast, "info");
    } else if (u.status === "done") {
      // Include the recording name and Open action when available.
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
      // Avoid duplicating the detail view's retry alert (#107).
      if (!isJobShown(u.job_id)) {
        toast(u.error ? translateError(u.error, t) : t.job.failedToast, "error");
      }
    }
  });

  const minutesEnded = useRef((_id: string, _made: boolean) => {});
  minutesEnded.current = (id, made) => {
    const row = recentsRef.current.find((r) => r.recording.id === id);
    const name = row && recordingTitle(row.recording, lang);
    const ready = name ? t.job.minutesReadyNamed(name) : t.job.minutesReady;
    const failed = name ? t.job.minutesFailedNamed(name) : t.job.minutesFailed;
    const open = { label: t.job.open, onClick: () => navigate({ view: "detail", id }) };
    toast(made ? ready : failed, made ? "success" : "error", isDetailOpen(id) ? undefined : open);
  };
  useMinutesFolder(lang, toast);
  useAutoMinutes(
    meeting.status !== "idle" || meetingStarting,
    useCallback(() => meetingRef.current.status !== "idle" || startingRef.current, []),
    useCallback((id, made) => minutesEnded.current(id, made), []),
  );

  // The prompt of another event that started meanwhile stays.
  const dismissPendingMeeting = useCallback((id: string) => {
    setPendingMeeting((cur) => (cur?.id === id ? null : cur));
    void clearPendingMeeting(id);
  }, []);
  /** Any recording answers the question about a call, also one that came while the recording started. */
  const dismissCall = useCallback(() => {
    const cur = pendingMeetingRef.current;
    if (cur?.app) dismissPendingMeeting(cur.id);
  }, [dismissPendingMeeting]);

  // Check permissions before capture. The caller navigates. Carry the title, mic opt-out and guests
  // through a permission retry only, then clear on exit (#349, #523).
  const deniedRef = useRef<DeniedMeeting>({ title: null, withoutMic: false, guests: [] });
  const peekDeniedMeeting = useCallback(() => deniedRef.current, []);
  useEffect(() => {
    if (route.view !== "meeting") deniedRef.current = { title: null, withoutMic: false, guests: [] };
  }, [route.view]);
  // Here and not on Home, because the menu bar icon follows the switch too.
  const [withoutMic, setWithoutMic] = useState(false);
  useEffect(() => {
    if (route.view !== "home") setWithoutMic(false);
  }, [route.view]);
  /** The state of the captions and the translation for a recording that has just started. */
  const begin = useCallback((language: TranslationTarget | null, next: Omit<MeetingState, "status" | "startedAt">) => {
    setMeetingLanguage(language);
    // Avoid translating into the source language.
    if (language) setTranslationTarget((cur) => (cur === language ? (language === "ja" ? "en" : "ja") : cur));
    translation.reset();
    setLiveSnapshot(null);
    setMeeting({ ...next, status: "capturing", startedAt: Date.now() });
  }, []);

  // A discarded recording holds the microphone for a moment. The next one starts after it.
  const discardingRef = useRef<Promise<void>>(Promise.resolve());

  const startMic = useCallback(async ({ diarize, title, guests, recordOnly }: MicOptions): Promise<boolean> => {
    if (meetingRef.current.status !== "idle" || startingRef.current) return false;
    const prompt = pendingMeetingRef.current;
    startingRef.current = true;
    setMeetingStarting(true);
    try {
      // Record even without an event.
      const event = title !== undefined ? { title, guests } : await resolveCurrentEvent().catch(() => null);
      const language = await transcribeLanguage();
      await discardingRef.current;
      await startMicRecording();
      begin(language, { title: event?.title ?? null, micOnly: { diarize }, recordOnly, guests: event?.guests });
      // As in startMeeting: the prompt must not come back after stopping.
      if (event && prompt) dismissPendingMeeting(prompt.id);
      dismissCall();
      navigate({ view: "recording" });
      return true;
    } catch (e) {
      toast(translateError(e, t), "error");
      return false;
    } finally {
      startingRef.current = false;
      setMeetingStarting(false);
    }
  }, [begin, dismissCall, dismissPendingMeeting, navigate, toast, t]);

  const startMeeting = useCallback(async (requested?: string | null, withoutMic = false, guests: string[] = []): Promise<MeetingStartResult> => {
    if (meetingRef.current.status !== "idle") return "started";
    if (startingRef.current) return "busy";
    const title = requested ?? null;
    const prompt = pendingMeetingRef.current;
    startingRef.current = true;
    setMeetingStarting(true);
    try {
      let granted = false;
      try {
        granted = await checkSystemAudioPermission();
      } catch {
        /* Treat failures as denied. */
      }
      // Show instructions in the meeting view without a toast.
      if (!granted) {
        deniedRef.current = { title, withoutMic, guests };
        return "denied";
      }
      // Let Rust resolve active events using the scheduler window. Default to Meeting on failure.
      // An empty title is a call that is in no calendar.
      const event = title !== null ? { title, guests } : await resolveCurrentEvent().catch(() => null);
      const language = await transcribeLanguage();
      await discardingRef.current;
      await startMeetingRecording(withoutMic);
      deniedRef.current = { title: null, withoutMic: false, guests: [] };
      begin(language, { title: event?.title || null, withoutMic, guests: event?.guests });
      // Dismiss the consumed prompt to prevent a repeat after stopping.
      if (event && prompt) dismissPendingMeeting(prompt.id);
      dismissCall();
      return "started";
    } catch (e) {
      toast(translateError(e, t), "error");
      return "error";
    } finally {
      startingRef.current = false;
      setMeetingStarting(false);
    }
  }, [begin, dismissCall, dismissPendingMeeting, toast, t]);

  // Stop, save and open details.
  const stopMeeting = useCallback(async () => {
    if (meetingRef.current.status !== "capturing") return;
    const wasTranslating = translationNow.current.enabled || translationNow.current.starting;
    translation.stop();
    const translations = translation.completed();
    const { micOnly, title, recordOnly = false, note = "" } = meetingRef.current;
    meetingRef.current = { ...meetingRef.current, status: "stopping", stoppedAt: Date.now() };
    setMeeting(meetingRef.current);
    const participants = finishParticipants(meetingRef.current.participants);
    // Somebody who left a microphone recording while it is saved, or who is typing, stays where they are.
    const stay = () => (micOnly && routeRef.current.view !== "recording") || hasUnsavedText();
    // For a note that has no other place left. It stays until the user takes it. `shown` gets what
    // removes the message that a failed copy shows.
    const copy = (read: () => Promise<string>, shown?: (remove: () => void) => void): ToastAction => ({
      label: t.note.copy,
      keep: true,
      onClick: () =>
        void read().then(copyText).then(
          () => toast(t.note.copied, "success"),
          (error) => {
            const remove = toast(t.note.copyFailed(String(error)), "error", copy(read, shown));
            shown?.(remove);
          },
        ),
    });
    try {
      const res = await (micOnly
        ? stopMicRecording(micOnly.diarize, title, translations, recordOnly, participants.names, note)
        : stopMeetingRecording(title, translations, recordOnly, participants.names, note));
      if (participants.refused) toast(t.participants.notSaved(participants.refused), "error");
      if (res.note_error) {
        writeNote(res.recording_id, note);
        saveNote(res.recording_id).catch((e) => {
          // Its page can have saved a newer text in the meantime, or do it later.
          if (noteIsSaved(res.recording_id)) return;
          const shown = (remove: () => void) => {
            if (noteIsSaved(res.recording_id)) remove();
            else whenSaved(res.recording_id, remove);
          };
          const action = copy(() => readNote(res.recording_id), shown);
          shown(toast(`${t.note.notSaved}: ${translateError(e, t)}`, "error", action));
        });
      }
      endMeeting();
      refreshRecents();
      const open = () => navigate({ view: "detail", id: res.recording_id });
      if (stay()) toast(t.recording.saved, "success", { label: t.job.open, onClick: open });
      else open();
    } catch (e) {
      if (String(e).startsWith("translation.history_invalid:")) {
        meetingRef.current = { ...meetingRef.current, status: "capturing", stoppedAt: undefined };
        setMeeting(meetingRef.current);
        if (wasTranslating) setResumeTranslation(true);
        toast(t.meeting.translation.saveInvalid, "error");
        if (!hasUnsavedText()) navigate({ view: micOnly ? "recording" : "meeting" });
        return;
      }
      toast(translateError(e, t), "error", note.trim() ? copy(async () => note) : undefined);
      endMeeting();
      if (!stay()) navigate({ view: "home" });
    }
  }, [toast, refreshRecents, navigate, t]);

  // The menu bar icon starts and stops a recording too (#630). A click that no longer fits does nothing. It
  // starts what the screen in front would: with the switch of Home, or the meeting that waits for the permission.
  useTrayRecord((start) => {
    if (!start) return void stopMeeting();
    if (meetingRef.current.status !== "idle") return;
    const denied = deniedRef.current;
    void startMeeting(denied.title, denied.withoutMic || withoutMic, denied.guests).then((result) => {
      if (result !== "started" && result !== "denied") return;
      const open = () => navigate({ view: "meeting" });
      if (!hasUnsavedText()) return open();
      const action = { label: t.job.open, onClick: open };
      if (result === "started") dropStarted.current = toast(t.recording.started, "success", action);
      else toast(t.meeting.permission.title, "error", action);
    });
  });
  useEffect(() => {
    const idle = meeting.status === "idle";
    // Without the menu bar icon there is nothing to tell.
    const enabled = idle ? !meetingStarting : meeting.status === "capturing";
    setTrayRecording(!idle, !!meeting.paused, enabled).catch(() => {});
  }, [meeting.status, meeting.paused, meetingStarting]);

  const recordingNow = useCallback(() => {
    const { status, micOnly } = meetingRef.current;
    if (status !== "idle") return micOnly ? "mic" : "meeting";
    return startingRef.current ? "meeting" : null;
  }, []);

  const setMeetingRecordOnly = useCallback((recordOnly: boolean) => {
    if (meetingRef.current.status !== "capturing") return;
    meetingRef.current = { ...meetingRef.current, recordOnly };
    setMeeting(meetingRef.current);
  }, []);

  const setMeetingParticipants = useCallback((participants: ParticipantList) => {
    if (meetingRef.current.status !== "capturing") return;
    meetingRef.current = { ...meetingRef.current, participants };
    setMeeting(meetingRef.current);
  }, []);

  const setMeetingNote = useCallback((note: string) => {
    if (meetingRef.current.status !== "capturing") return;
    meetingRef.current = { ...meetingRef.current, note };
    setMeeting(meetingRef.current);
  }, []);

  const pauseMeeting = useCallback(async (paused: boolean) => {
    const { status, startedAt } = meetingRef.current;
    if (status !== "capturing") return;
    try {
      await pauseRecording(paused);
    } catch (e) {
      toast(translateError(e, t), "error");
      return;
    }
    // Kept while Stop is saving too: a refused Stop goes on with the recording.
    if (meetingRef.current.startedAt !== startedAt) return;
    meetingRef.current = { ...meetingRef.current, paused };
    setMeeting(meetingRef.current);
  }, [toast, t]);
  useTrayPause((paused) => void pauseMeeting(paused));

  useEffect(() => {
    if (!resumeTranslation || meeting.status !== "capturing") return;
    setResumeTranslation(false);
    translation.start(translationTarget);
  }, [resumeTranslation, meeting.status, translation, translationTarget]);

  // Discard an accidental recording without saving.
  const discardMeeting = useCallback(async () => {
    // Never race discard against saving.
    if (meetingRef.current.status !== "capturing") return;
    const { micOnly } = meetingRef.current;
    translation.reset();
    setLiveSnapshot(null);
    endMeeting();
    // Resources of a meeting may already be released.
    discardingRef.current = micOnly
      ? cancelMicRecording().then(
          () => void toast(t.recording.discarded, "info"),
          (e) => void toast(translateError(e, t), "error"),
        )
      : cancelMeetingRecording().catch(() => {});
    await discardingRef.current;
  }, [toast, t]);

  // Guard memory across screens. Warn once at 90 minutes and stop and save once at three hours, even
  // if saving fails (#228).
  const longWarnedRef = useRef(false);
  const autoStopTriedRef = useRef<number | null>(null);
  useEffect(() => {
    if (meeting.status !== "capturing" || meeting.startedAt == null || meeting.micOnly) {
      // Retain guards through stopping in case capture resumes.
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
  }, [meeting.status, meeting.startedAt, meeting.micOnly, toast, stopMeeting, t]);

  // One action of the prompt at a time.
  const actOnPrompt = useCallback(async (action: () => Promise<void>) => {
    if (promptBusyRef.current) return;
    promptBusyRef.current = true;
    setPromptBusy(true);
    try {
      await action();
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      promptBusyRef.current = false;
      setPromptBusy(false);
    }
  }, [toast, t]);

  // Record with the event title: both sides of an online meeting, or the room with speaker separation.
  const recordPendingMeeting = (event: StartingMeeting, kind: MeetingKind) =>
    actOnPrompt(async () => {
      if (kind === "online") {
        // The title of a call is empty, which also keeps the event of this time from naming it.
        const result = await startMeeting(event.title, false, event.guests);
        // The error is on screen already, and the prompt stays for another try.
        if (result === "error" || result === "busy") return;
        // Without the permission, that screen explains it and starts the meeting with the same title.
        navigate({ view: "meeting" });
      } else {
        // As above: the prompt stays when it did not start.
        if (!(await startMic({ diarize: true, title: event.title, guests: event.guests, recordOnly: false }))) return;
      }
      dismissPendingMeeting(event.id);
      // A selection other than the suggested one counts for the next times too. The recording runs,
      // so a failure to save it needs its own text.
      if (event.series && kind !== event.kind) {
        rememberEventChoice(event.series, event.title, kind).catch(() =>
          toast(t.app.meetingStartPrompt.choiceNotSaved, "error"),
        );
      }
    });

  const silencePendingMeeting = (event: StartingMeeting) =>
    actOnPrompt(async () => {
      if (event.series) await rememberEventChoice(event.series, event.title, "silent");
      setSilencedCount((n) => n + 1);
      dismissPendingMeeting(event.id);
    });

  // Suppress prompts while a recording runs.
  const showMeetingPrompt = !!pendingMeeting && meeting.status === "idle";

  return (
    <I18nCtx.Provider value={{ lang, t: dicts[lang], setLang }}>
    <AppCtx.Provider
      value={{ route, navigate, toast, refreshRecents, meeting, recordingNow, meetingStarting, startMic, silencedCount, withoutMic, setWithoutMic, startMeeting, peekDeniedMeeting, stopMeeting, setMeetingRecordOnly, setMeetingParticipants, setMeetingNote, pauseMeeting, discardMeeting, liveSnapshot, translation, translationTarget, setTranslationTarget, meetingLanguage, applyMeetingLanguage }}
    >
      {/* A dialog makes this part unreachable (components/ui.tsx). */}
      <div id="mj-app" className="flex h-screen w-screen overflow-hidden bg-bg text-body">
        <Sidebar recents={recents} activeJobIds={activeJobIds} />
        <main id="mj-main" className="relative outline-none min-w-0 flex-1 overflow-y-auto">
          <Router route={route} />
        </main>
      </div>


      {/* Click to record a scheduled meeting (ADR-0026). */}
      {showMeetingPrompt && pendingMeeting && (
        <MeetingStartPrompt
          key={pendingMeeting.id}
          meeting={pendingMeeting}
          busy={promptBusy || meetingStarting}
          onRecord={(kind) => void recordPendingMeeting(pendingMeeting, kind)}
          onSilence={() => void silencePendingMeeting(pendingMeeting)}
          onDismiss={() => dismissPendingMeeting(pendingMeeting.id)}
        />
      )}

      {/* Toasts */}
      <div role="status" className="pointer-events-none fixed bottom-5 left-1/2 z-[60] flex -translate-x-1/2 flex-col items-center gap-2">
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
            {t.action?.keep && (
              <button
                onClick={() => dropToast(t.id)}
                aria-label={dicts[lang].common.close}
                className="pointer-events-auto rounded-md p-1 text-dim transition-colors hover:text-ink"
              >
                <XIcon size={13} />
              </button>
            )}
          </div>
        ))}
      </div>
    </AppCtx.Provider>
    </I18nCtx.Provider>
  );
}

function Router({ route }: { route: Route }) {
  switch (route.view) {
    case "home":
      return <HomeView />;
    case "history":
      return <HistoryView person={route.person} />;
    case "detail":
      // Remount per recording to reset playback, tracking, search and stop state (#110).
      return route.id ? <DetailView key={route.id} id={route.id} line={route.line} find={route.find} note={route.note} /> : <HomeView />;
    case "settings":
      return <SettingsView section={route.section} />;
    case "meeting":
    case "recording":
      return <MeetingView />;
    case "speakers":
      return <SpeakersView />;
    case "dictation":
      return <DictationView />;
    case "digest":
      // Series digest with the recording ID as return target (#431).
      return route.id ? <SeriesDigest key={route.id} recordingId={route.id} /> : <HomeView />;
    default:
      return <HomeView />;
  }
}

export default App;
