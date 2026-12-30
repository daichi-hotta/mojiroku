// The screen of a running recording: an online meeting, or only the microphone (#473).
import { useCallback, useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { relaunch } from "@tauri-apps/plugin-process";
import { useApp } from "@/lib/app";
import { checkSystemAudioPermission, getMeetingLanguage, liveTranslationSupported, recordingPosition, setMeetingLanguage } from "@/lib/tauri";
import { cx } from "@/lib/cx";
import { translateError, useI18n } from "@/i18n";
import { elapsedSeconds, formatTimestamp } from "@/lib/types";
import { Button, ConfirmDialog, MoreMenu, Spinner } from "@/components/ui";
import { LevelWave, RecordingDot } from "@/components/composite";
import { SILENCE_WARN_SEC, useRecordingLevels } from "@/lib/levels";
import { TRANSLATION_MODEL_FILE, startModelDownload, useModelDownloads } from "@/lib/modelDownloads";
import { NO_PARTICIPANTS } from "@/lib/participants";
import { getTranslationPanelOpen, setTranslationPanelOpen } from "@/lib/prefs";
import {
  FileAudioIcon,
  MicIcon,
  PauseIcon,
  PencilIcon,
  PlayIcon,
  ShieldIcon,
  SpeakerIcon,
  StopIcon,
  TranslateIcon,
  TrashIcon,
  UsersIcon,
  VideoIcon,
  XIcon,
} from "@/components/icons";

import { MAX_NOTE_CHARS } from "@/lib/notes";
import { AddTimeButton, markCursor } from "@/components/AddTimeButton";
import { ParticipantsField } from "@/components/ParticipantsField";
import { Caption } from "./Caption";
import { LiveTranslationPanel } from "./LiveTranslationPanel";
import { ModelSetupCard, useLiveModels } from "@/features/setup/ModelSetup";

// Warn after both tracks stay silent this long.
const MEETING_SILENCE_WARN_SEC = 20;

// Open screen and system audio privacy settings.
const SCREEN_CAPTURE_SETTINGS = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

// Detect missing live models at meeting start.
const unavailableMeetings = new Set<number>();

export function MeetingView() {
  const {
    meeting,
    stopMeeting,
    setMeetingRecordOnly,
    setMeetingParticipants,
    setMeetingNote,
    pauseMeeting,
    discardMeeting,
    liveSnapshot,
    translation,
    translationTarget,
    setTranslationTarget,
    meetingLanguage,
    applyMeetingLanguage,
    route,
    navigate,
    toast,
  } = useApp();
  const { t } = useI18n();
  const { micOnly } = meeting;
  const capturing = meeting.status === "capturing";
  const stopping = meeting.status === "stopping";
  const paused = !!meeting.paused;
  // Audio-only mode skips transcription on stop (#224).
  const recordOnly = meeting.recordOnly ?? false;
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [noteOpen, setNoteOpen] = useState(!!meeting.note);
  const noteRef = useRef<HTMLTextAreaElement | null>(null);

  // Hide the panel for a full-width transcript.
  const [translationOpen, setTranslationOpen] = useState(getTranslationPanelOpen);
  const showTranslation = (open: boolean) => {
    setTranslationOpen(open);
    setTranslationPanelOpen(open);
  };
  const { downloads } = useModelDownloads();
  const translationModel = downloads[TRANSLATION_MODEL_FILE];
  const translationModelReady = translationModel?.status === "ready";
  // Track whether opening the panel should start translation.
  const [wantTranslation, setWantTranslation] = useState(getTranslationPanelOpen);
  // Check memory before offering translation.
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
  // A language saved in Settings while recording also changes the running recording (Rust does it),
  // so ask for it once when the screen opens (#357). null = nothing is recorded.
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
  // App resumes translation if saving fails.
  useEffect(() => {
    if (!capturing) setConfirmDiscard(false);
  }, [capturing]);
  useEffect(() => {
    if (!wantTranslation || !translationOpen || !capturing || !translationModelReady) return;
    if (translation.enabled || translation.starting || translation.unavailable || translation.historyFull) return;
    translation.start(translationTarget);
    setWantTranslation(false);
  }, [wantTranslation, translationOpen, capturing, translationModelReady, translation, translationTarget]);

  // Live transcript with finalized lines and a provisional tail.
  const liveLines = liveSnapshot?.lines ?? [];
  const liveModels = useLiveModels();
  // Check model availability at the start of this session.
  const startedAt = meeting.startedAt;
  if (capturing && startedAt !== null && liveModels.ready === false) unavailableMeetings.add(startedAt);
  const liveUnavailable = capturing && startedAt !== null && unavailableMeetings.has(startedAt);
  // A pause is silent on purpose.
  const levels = useRecordingLevels(capturing && !paused);
  // Monitor system audio only when the mic is excluded (#349).
  const withoutMic = meeting.withoutMic ?? false;
  const silentFor = (track: "mic" | "system", sec: number) => (levels[track]?.silentSec ?? 0) >= sec;
  const silent =
    capturing &&
    !paused &&
    (micOnly
      ? silentFor("mic", SILENCE_WARN_SEC)
      : (withoutMic || silentFor("mic", MEETING_SILENCE_WARN_SEC)) && silentFor("system", MEETING_SILENCE_WARN_SEC));
  const liveScrollRef = useRef<HTMLDivElement | null>(null);

  // Use startedAt so elapsed time survives navigation.
  const [, forceTick] = useState(0);
  useEffect(() => {
    if (meeting.status === "idle") return;
    const id = window.setInterval(() => forceTick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, [meeting.status]);
  const elapsed = elapsedSeconds(meeting.startedAt, meeting.stoppedAt ?? Date.now());

  // Scroll to the latest line.
  useEffect(() => {
    const el = liveScrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [liveLines]);

  // A microphone recording starts on Home, so without one there is nothing to show here.
  const gone = meeting.status === "idle" && route.view === "recording";
  useEffect(() => {
    if (gone) navigate({ view: "home" });
  }, [gone, navigate]);
  if (gone) return null;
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
              // Close the panel on stop.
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
          {micOnly ? <MicIcon size={16} /> : <VideoIcon size={16} />}
        </span>
        <h1 className="min-w-0 flex-1 truncate text-[15px] font-bold text-ink">
          <span className="max-xl:sr-only">{micOnly ? t.recording.title : t.meeting.live.title}</span>
        </h1>

        {/* The language of the rest of the recording (#357). It also works with "Save audio only". */}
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

        {/* Remote system audio and local mic levels. */}
        <div className="flex h-8 shrink-0 items-center gap-2.5 rounded-full border border-border-2 bg-surface-2 px-3 text-[11px] text-sub">
          {!micOnly && (
            <>
              <span className="flex items-center gap-1.5 text-body">
                <SpeakerIcon size={13} />
                <span className="text-sub max-xl:sr-only">{t.meeting.live.other}</span>
                <LevelWave value={levels.system?.meter ?? 0} label={t.meeting.live.systemLevel} bars={8} maxHeight={12} />
              </span>
              <span aria-hidden="true" className="h-4 w-px bg-border-3" />
            </>
          )}
          {withoutMic ? (
            <span className="flex items-center gap-1.5 text-sub" title={t.meeting.live.micOff}>
              <MicIcon size={13} />
              <span className="max-xl:sr-only">{t.meeting.live.micOff}</span>
            </span>
          ) : (
            <span className="flex items-center gap-1.5 text-green">
              <MicIcon size={13} />
              {/* In person the microphone hears everybody, not only the user. */}
              <span className="text-sub max-xl:sr-only">{micOnly ? t.recording.mic : t.meeting.live.self}</span>
              <LevelWave
                value={levels.mic?.meter ?? 0}
                label={micOnly ? t.recording.mic : t.meeting.live.micLevel}
                bars={8}
                maxHeight={12}
              />
            </span>
          )}
        </div>

        <span className="flex shrink-0 items-center gap-2">
          <RecordingDot paused={paused} />
          <span className="font-mono text-[13px] text-ink tnum">{formatTimestamp(elapsed * 1000)}</span>
        </span>

        <Button
          variant="secondary"
          size="sm"
          className="shrink-0 whitespace-nowrap"
          icon={paused ? <PlayIcon size={14} /> : <PauseIcon size={14} />}
          title={paused ? t.recording.resume : t.recording.pause}
          onClick={() => void pauseMeeting(!paused)}
          disabled={!capturing}
        >
          <span className="max-xl:sr-only">{paused ? t.recording.resume : t.recording.pause}</span>
        </Button>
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

      <div className="flex min-h-11 shrink-0 items-start gap-2.5 border-b border-line px-5 py-2">
        <span aria-hidden="true" className="flex h-7 shrink-0 items-center gap-1.5 text-[12px] text-muted">
          <UsersIcon size={14} />
          {t.participants.label}
        </span>
        <ParticipantsField
          list={meeting.participants ?? NO_PARTICIPANTS}
          onChange={setMeetingParticipants}
          guests={meeting.guests}
          placeholder={t.participants.name}
          disabled={!capturing}
        />
        <button
          type="button"
          aria-expanded={noteOpen}
          onClick={() => setNoteOpen((open) => !open)}
          className={cx(
            "ml-auto flex h-7 shrink-0 items-center gap-1.5 rounded-ctl border border-border-3 px-2.5 text-[12px] transition-colors hover:bg-hover",
            noteOpen ? "bg-hover text-ink" : "text-sub",
          )}
        >
          <PencilIcon size={13} />
          {t.note.label}
        </button>
      </div>
      {noteOpen && (
        <div className="shrink-0 border-b border-line px-5 py-2.5">
          <textarea
            ref={noteRef}
            onFocus={markCursor}
            // Not when the screen opens again with a note.
            autoFocus={!meeting.note}
            aria-label={t.note.label}
            placeholder={t.note.placeholder}
            value={meeting.note ?? ""}
            maxLength={MAX_NOTE_CHARS}
            onChange={(e) => setMeetingNote(e.target.value)}
            disabled={!capturing}
            className="block h-24 max-h-[40vh] min-h-16 w-full resize-y rounded-ctl border border-border-3 bg-surface px-3.5 py-2.5 text-[14px] leading-6 text-ink placeholder:text-faint disabled:opacity-60"
          />
          <div className="mt-1.5 flex items-center gap-3">
            <AddTimeButton
              field={noteRef}
              // Not from the clock on the screen, which goes on while the computer sleeps.
              now={() => recordingPosition().catch(() => elapsedSeconds(meeting.startedAt, Date.now()) * 1000)}
              disabled={!capturing}
            />
            {(meeting.note?.length ?? 0) >= MAX_NOTE_CHARS && (
              <p role="status" className="text-[12px] text-muted">{t.note.full}</p>
            )}
          </div>
        </div>
      )}

      {capturing && paused && (
        <p role="status" className="mx-5 mt-3 rounded-ctl border border-amber/30 bg-amber/10 px-3 py-2 text-[12px] text-amber">
          {t.recording.pausedNote}
        </p>
      )}
      {(silent || levels.systemLost) && (
        <p role="alert" className="mx-5 mt-3 rounded-ctl border border-amber/30 bg-amber/10 px-3 py-2 text-[12px] text-amber">
          {levels.systemLost
            ? t.meeting.live.systemLost
            : micOnly
              ? t.recording.silentWarning
              : withoutMic
                ? t.meeting.live.silentWarningNoMic
                : t.meeting.live.silentWarning}
        </p>
      )}

      <div className="flex min-h-0 flex-1">
        <section className="flex min-w-0 flex-1 flex-col">
          {/* `relative` keeps the screen reader text of the captions (absolute) in this list; without it
              the text stretched the whole window. */}
          <div ref={liveScrollRef} className="relative min-h-0 flex-1 overflow-auto">
            <div className="mx-auto w-full max-w-[720px] px-8 pb-6 pt-6">
              <h2
                className="mb-4 border-b border-line pb-2 text-[11px] font-medium text-muted"
                style={{ letterSpacing: ".08em" }}
              >
                {t.meeting.live.transcriptLabel}
              </h2>
              {liveLines.length > 0 ? (
                // Live text is provisional until the final transcript.
                liveLines.map((l, i) => (
                  <Caption
                    key={l.id}
                    // One microphone for everybody: there are no sides.
                    track={micOnly ? undefined : l.track}
                    previous={liveLines[i - 1]?.track}
                    final={l.committed}
                    className={translationOpen ? "max-w-[86%]" : "max-w-[76%] max-xl:max-w-[82%]"}
                  >
                    {l.text}
                    {!l.committed && (
                      <span className="ml-1 inline-block h-3.5 w-0.5 animate-mjpulse bg-brand align-middle" />
                    )}
                  </Caption>
                ))
              ) : liveUnavailable ? (
                // Explain missing live models (#112).
                <div className="pt-8">
                  {liveModels.ready === false ? (
                    <ModelSetupCard variant="live" />
                  ) : (
                    <p className="text-center text-[13px] leading-relaxed text-muted">{t.setup.readyNextMeeting}</p>
                  )}
                </div>
              ) : paused ? null : (
                <div className="flex flex-col items-center gap-2.5 pt-16 text-center">
                  <span className="h-2 w-2 animate-mjpulse rounded-full bg-live" />
                  <span className="text-[13px] text-body">{t.meeting.live.empty}</span>
                </div>
              )}
            </div>
          </div>
          {liveLines.length > 0 && (
            <p className="shrink-0 border-t border-line px-5 py-2 text-center text-[11px] text-faint">
              {recordOnly
                ? t.meeting.live.draftFooterRecordOnly
                : micOnly && !micOnly.diarize
                  ? t.recording.draftFooter
                  : t.meeting.live.draftFooter}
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
            sides={!micOnly}
            supported={translationSupported}
          />
        )}
      </div>

      <ConfirmDialog
        // Abort discard if saving begins during confirmation.
        open={confirmDiscard && capturing}
        title={t.meeting.discardConfirm.title}
        body={t.meeting.discardConfirm.body}
        confirmLabel={t.meeting.discardConfirm.confirm}
        cancelLabel={t.meeting.discardConfirm.keep}
        onConfirm={() => {
          setConfirmDiscard(false);
          if (!capturing) return;
          // Leave at once: the worker may still be in a run of Whisper, and until it ends the user
          // can be on any other screen.
          void discardMeeting();
          navigate({ view: "home" });
        }}
        onCancel={() => setConfirmDiscard(false)}
      />
    </div>
  );
}

/**
 * Idle meeting screen.
 */
function PermissionGate() {
  const { startMeeting, peekDeniedMeeting, toast } = useApp();
  const { t } = useI18n();
  const copy = t.meeting.permission;
  // Null while checking permissions.
  const [granted, setGranted] = useState<boolean | null>(null);
  const [openedSettings, setOpenedSettings] = useState(false);
  const [notYet, setNotYet] = useState(false);
  const busy = useRef(false);
  // Discard permission results after navigation.
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  // Recheck on return only after showing missing permissions.
  const waitingForGrant = useRef(false);
  const start = useCallback(async () => {
    // Retain the calendar title from home.
    const denied = peekDeniedMeeting();
    const r = await startMeeting(denied.title, denied.withoutMic, denied.guests);
    // Handle permission changes between check and start.
    if (r === "denied" && mounted.current) {
      waitingForGrant.current = true;
      setGranted(false);
    }
  }, [startMeeting, peekDeniedMeeting]);
  const restart = useCallback(() => {
    relaunch().catch(() => toast(copy.restartFailed, "error"));
  }, [toast, copy]);

  const check = useCallback(
    async (autoStart: boolean): Promise<boolean> => {
      if (busy.current) return false;
      busy.current = true;
      try {
        let ok = false;
        try {
          ok = await checkSystemAudioPermission();
        } catch {
          /* Treat unknown status as denied. */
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
    // Check once, then on focus.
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
            </div>
            <div className="mt-4 flex gap-2">
              <Button variant="primary" onClick={restart}>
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
