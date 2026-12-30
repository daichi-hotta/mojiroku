// Home is the new recording screen (#115).
import { useCallback, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useApp } from "@/lib/app";
import { ModelSetupCard } from "@/features/setup/ModelSetup";
import { cx } from "@/lib/cx";
import { translateError, useI18n } from "@/i18n";
import { getSettings, listCalendarEvents, transcribeFile } from "@/lib/tauri";
import { closeDictationHint, getDiarizePref, getDictationHintClosed } from "@/lib/prefs";
import { isAddingFiles, isHomeOpen, setAddingFiles, useAddingFiles } from "@/lib/fileImport";
import { useElapsed } from "@/lib/useElapsed";
import { formatEventTime, formatTimestamp, type CalendarEvent } from "@/lib/types";
import { Button, IconButton, Toggle } from "@/components/ui";
import { RecordingDot } from "@/components/composite";
import { CalendarIcon, DictationIcon, FileAudioIcon, MicIcon, VideoIcon, XIcon } from "@/components/icons";
import { OpenTodos } from "./OpenTodos";

/** Treat events with no end time as active for this duration. */
const OPEN_ENDED_MS = 60 * 60 * 1000;

/** Upcoming and ongoing events. */
export function upcomingEvents(evs: CalendarEvent[], now: number): CalendarEvent[] {
  return evs.filter((e) => {
    const start = new Date(e.start).getTime();
    const end = e.end ? new Date(e.end).getTime() : start + OPEN_ENDED_MS;
    return end >= now;
  });
}

// Keep in sync with the Rust import allowlist. The app keeps only the sound of a video (ADR-0097).
const IMPORT_EXT = ["mp3", "wav", "m4a", "aac", "aiff", "flac", "ogg", "mp4", "m4v", "mov"];
const canImport = (p: string) => IMPORT_EXT.some((x) => p.toLowerCase().endsWith(`.${x}`));
/** Failed files that get a message of their own. */
const FAILURES_SHOWN = 3;
const fileName = (p: string) => p.split(/[\\/]/).pop() || p;

export function HomeView() {
  const { navigate, toast, refreshRecents, meeting, meetingStarting, startMic, startMeeting, withoutMic, setWithoutMic } = useApp();
  const { t, lang } = useI18n();
  const [events, setEvents] = useState<CalendarEvent[]>([]);
  useEffect(() => {
    // Hide events when no calendar is connected.
    listCalendarEvents()
      .then((evs) => setEvents(upcomingEvents(evs, Date.now()).slice(0, 3)))
      .catch(() => setEvents([]));
  }, []);
  // Show the dictation hint only once the settings say dictation is off, so it never flashes (#492).
  const [dictationHint, setDictationHint] = useState(false);
  useEffect(() => {
    if (getDictationHintClosed()) return;
    let active = true;
    getSettings().then((s) => active && setDictationHint(!s.dictation_enabled), () => {});
    return () => {
      active = false;
    };
  }, []);
  // Save audio now and transcribe later (ADR-0024).
  const [recordOnly, setRecordOnly] = useState(false);
  // Exclude mic audio for online meetings only (#349).
  const busy = useAddingFiles();
  const [dragOver, setDragOver] = useState(false);

  // Read current recording state from drag handlers.
  const recordOnlyRef = useRef(recordOnly);
  recordOnlyRef.current = recordOnly;
  // Block imports during capture.
  const meetingActiveRef = useRef<false | "meeting" | "mic">(false);
  meetingActiveRef.current = meeting.status !== "idle" && (meeting.micOnly ? "mic" : "meeting");

  // Start idle meetings and open the meeting screen.
  const beginMeeting = useCallback(async (event?: CalendarEvent) => {
    if (meeting.status !== "idle") {
      if (meeting.micOnly) toast(t.home.micBusy, "info");
      else navigate({ view: "meeting" });
      return;
    }
    const r = await startMeeting(event?.title, withoutMic, event?.guests);
    // Show capture or permission instructions as appropriate.
    if (r === "started" || r === "denied") navigate({ view: "meeting" });
  }, [meeting.status, meeting.micOnly, startMeeting, navigate, toast, t, withoutMic]);

  /** `skipped`: files of other types came with these and are left out. */
  const runFiles = useCallback(
    async (paths: string[], skipped = false) => {
      if (meetingActiveRef.current) {
        toast(meetingActiveRef.current === "mic" ? t.home.micBusy : t.home.meetingBusy, "info");
        return;
      }
      if (isAddingFiles()) return;
      setAddingFiles(true);
      // The same choices for every file, also when they change meanwhile.
      const diarize = getDiarizePref();
      const recordOnly = recordOnlyRef.current;
      const several = paths.length > 1;
      const added: string[] = [];
      const failed: string[] = [];
      for (const path of paths) {
        try {
          added.push((await transcribeFile(path, diarize, recordOnly)).recording_id);
          refreshRecents();
        } catch (e) {
          const reason = translateError(e, t);
          failed.push(several ? `${fileName(path)}: ${reason}` : reason);
        }
      }
      setAddingFiles(false);
      // Only now, or they are gone before the last file is copied. Nothing else shows these files.
      failed.slice(0, FAILURES_SHOWN).forEach((message) => toast(message, "error"));
      if (failed.length > FAILURES_SHOWN) toast(t.home.moreFilesFailed(failed.length - FAILURES_SHOWN), "error");
      if (skipped) toast(t.home.otherFilesSkipped, "info");
      if (added.length === 0) return;
      if (!several) {
        navigate({ view: "detail", id: added[0] });
        return;
      }
      toast(t.home.filesAdded(added.length), "success");
      // Copying several files takes a while. Whoever left Home meanwhile stays where they are.
      if (isHomeOpen()) navigate({ view: "history" });
    },
    [navigate, toast, refreshRecents, t],
  );

  const pickFile = useCallback(async () => {
    const selected = await open({
      multiple: true,
      directory: false,
      filters: [{ name: t.home.audioFilterName, extensions: IMPORT_EXT }],
    });
    if (selected?.length) void runFiles(selected);
  }, [runFiles, t]);

  // Handle OS file drops through Tauri.
  useEffect(() => {
    let active = true;
    const unlistenP = getCurrentWebview().onDragDropEvent((e) => {
      if (!active) return;
      if (e.payload.type === "over" || e.payload.type === "enter") setDragOver(true);
      else if (e.payload.type === "leave") setDragOver(false);
      else if (e.payload.type === "drop") {
        setDragOver(false);
        if (isAddingFiles()) return; // Ignore drops while busy.
        const { paths } = e.payload;
        const files = paths.filter(canImport);
        if (files.length > 0) void runFiles(files, files.length < paths.length);
        else if (paths.length > 0)
          toast(t.home.unsupportedFile, "error");
      }
    });
    return () => {
      active = false;
      unlistenP.then((un) => un());
    };
  }, [runFiles, toast, t]);

  const beginMic = useCallback(async () => {
    if (meeting.status !== "idle") {
      if (meeting.micOnly) navigate({ view: "recording" });
      else toast(t.home.meetingBusy, "info");
      return;
    }
    await startMic({ diarize: getDiarizePref(), recordOnly });
  }, [navigate, toast, recordOnly, meeting.status, meeting.micOnly, startMic, t]);

  const micRunning = !!meeting.micOnly;
  const recording = meeting.status !== "idle" && !micRunning;
  // Lock competing cards during meeting startup.
  const locked = busy || recording || meetingStarting;
  const elapsed = formatTimestamp(useElapsed(recording ? meeting.startedAt : null) * 1000);

  const card =
    "flex flex-col items-start gap-3 rounded-card border px-4 py-4 text-left transition-colors disabled:cursor-not-allowed disabled:opacity-45";

  return (
    <div className="mx-auto flex max-w-[760px] flex-col gap-6 px-8 py-10">
      <header>
        <h1 className="text-[22px] font-bold text-ink">{t.home.title}</h1>
      </header>

      {/* Prepare missing transcription models on first use (#112). */}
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
                  <RecordingDot paused={!!meeting.paused} />
                  {meeting.paused ? t.recording.paused : t.home.online.recording} · <span className="font-mono tnum">{elapsed}</span>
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
            onClick={() => void beginMic()}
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

        {/* Scope audio-only to in-person recordings and files, and mic exclusion to meetings. */}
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
            className={cx("flex items-center gap-2", (recording || micRunning) && "opacity-45")}
            title={t.home.withoutMic.desc}
          >
            <Toggle
              checked={recording ? (meeting.withoutMic ?? false) : withoutMic}
              onChange={setWithoutMic}
              disabled={recording || meetingStarting || micRunning}
              label={t.home.withoutMic.title}
            />
            {t.home.withoutMic.title}
          </label>
        </div>
      </section>

      {dictationHint && (
        <div className="flex items-center gap-3 rounded-card border border-border bg-surface-2 py-2 pl-4 pr-2 text-[13px] text-body">
          <DictationIcon size={16} className="shrink-0 text-brand-light" />
          <span className="min-w-0 flex-1">{t.home.dictationHint.text}</span>
          <Button size="sm" onClick={() => navigate({ view: "dictation" })}>{t.home.dictationHint.open}</Button>
          <IconButton
            label={t.home.dictationHint.close}
            onClick={() => {
              closeDictationHint();
              setDictationHint(false);
            }}
          >
            <XIcon size={14} />
          </IconButton>
        </div>
      )}

      {/* Start meetings using titles from connected calendars. */}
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
                  onClick={() => void beginMeeting(ev)}
                  disabled={recording || meetingStarting}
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
