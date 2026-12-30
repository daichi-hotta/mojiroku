// Mirror mojiroku-core schemas.
import { dicts, type Locale } from "@/i18n";

export interface Segment {
  /**
   * Database index identifying one turn.
   */
  idx: number;
  start_ms: number;
  end_ms: number;
  text: string;
  speaker_id: string | null;
}

export interface Transcript {
  language: string | null;
  segments: Segment[];
}

/** Matches Rust schemas::Speaker. */
export interface Speaker {
  id: string;
  label: string;
  display_name: string | null;
}

export interface ActionItem {
  text: string;
  assignee: string | null;
  due: string | null;
  /** Task completion may be absent in legacy records (#336). */
  done?: boolean;
}

/** An open task across recordings. */
export interface OpenActionItem {
  recording_id: string;
  recording_title: string | null;
  recording_created_at: string;
  /** Recording source type. */
  recording_source_type?: SourceType;
  recording_duration_ms?: number;
  template_id: string;
  /** Index within Summary.action_items. */
  index: number;
  text: string;
  assignee: string | null;
  /** Whom `assignee` can mean: "self" for the user, "everyone" for a team, and names of speakers. */
  people: string[];
  /** Whether nobody but `people` can be meant. */
  owner_is_clear: boolean;
  due: string | null;
}

/** Recurring meeting digest. */
export interface SeriesDigest {
  /** Raw title of the newest recording. */
  title: string;
  /** Total recording count, independent of session limit. */
  total: number;
  /** Newest first. */
  sessions: { recording_id: string; title: string; created_at: string }[];
  /** Read each session's latest minutes in session order. */
  decisions: { recording_id: string; text: string }[];
  open_items: OpenActionItem[];
}

export interface Summary {
  template_id: string;
  content: string;
  action_items: ActionItem[];
  /** Source text or speakers changed after generation.
   * Optional for legacy clients and records. */
  stale?: boolean;
}

export interface SummaryTemplate {
  id: string;
  name: string;
  kind: "minutes" | "summary" | "action_items" | "custom";
  prompt: string;
}

/** User-defined summary template. */
export interface CustomTemplate {
  id: string;
  name: string;
  prompt: string;
}

// Background jobs (ADR-0024)

/** Snapshot parameters when queueing. */
export interface JobParams {
  diarize: boolean;
  stt_lang: string | null;
  transcription_model: string;
  lang: string;
  /** Name speakers from the speaker library after separation (Issue #227). Old jobs: false. */
  auto_name?: boolean;
}

/** Heavy transcription or speaker separation job. */
export interface Job {
  id: string;
  recording_id: string;
  /** "transcribe" | "diarize" */
  kind: string;
  /** "pending" | "running" | "done" | "failed" | "canceled" */
  status: string;
  params: JobParams;
  /** Most recent processing stage. */
  stage: string | null;
  /** Translate failure keys with translateError. */
  error: string | null;
  created_at: string;
  updated_at: string;
}

/** Result of stop, import and queue commands. */
export interface StartJobResult {
  recording_id: string;
  /** No job ID for audio-only saves. */
  job_id: string | null;
  /** Why the note of the user was not saved with the recording (#644). */
  note_error?: string;
}

/** Background title generation after transcription (#4). */
export const TITLE_JOB_KIND = "title";
/** Saved transcript translation (ADR-0062). */
export const TRANSLATE_JOB_KIND = "translate";

/** Payload of job://update. */
export interface JobUpdate {
  job_id: string;
  recording_id: string;
  kind: string;
  status: string;
  stage: string | null;
  done: number;
  total: number | null;
  error: string | null;
}

export interface Progress {
  stage:
    | "download"
    | "decode"
    | "transcribe"
    | "diarization"
    | "merge"
    | "download_llm"
    | "summarize"
    | "ask"
    | string;
  done: number;
  total: number | null;
  /** Recording ID for summary progress. */
  recording_id?: string;
}

/** Answer from ask_recording (#37). */
export interface AskAnswer {
  text: string;
  sources: AskSource[];
  found: boolean;
  omitted: { start_ms: number; end_ms: number } | null;
}

/** Answer from ask_meetings (ADR-0096). */
export interface MeetingsAnswer {
  text: string;
  found: boolean;
  /** `number` stands in brackets in the text. */
  meetings: { number: number; recording_id: string; stale: boolean }[];
  /** How many of the oldest were not read. */
  left_out: number;
  /** A part of the others was not read either. */
  cut: boolean;
}

/** A recording of a question about several. */
export interface AskedMeeting {
  recording_id: string;
  day: string;
  title: string;
  /** From an audio file: `day` is the one on which it was added, and says so. */
  imported: boolean;
}

export interface AskSource {
  start_ms: number;
  speaker: string | null;
  text: string;
}

// "system": an online meeting recorded without the microphone (Mac audio only, #349).
export type SourceType = "file" | "mic" | "live" | "system";

/** Recorded as a meeting (live captions, re-detecting speakers). "system" is one without the mic. */
export const isMeetingSource = (t: SourceType) => t === "live" || t === "system";

/** Root history entry for a recording. */
export interface Recording {
  id: string;
  source_type: SourceType;
  title: string | null;
  duration_ms: number;
  sample_rate: number;
  created_at: string;
}

/** Recording details from the Rust store. */
export interface RecordingDetail {
  recording: Recording;
  transcript: Transcript;
  summaries: Summary[];
  /** Only diarized recordings have speakers. Older entries use an empty array.
   * Rust always returns an array via #[serde(default)] on the Vec. */
  speakers: Speaker[];
  /** Pending or running job, if any.
   * Null for untouched or completed recordings. Support older databases. */
  active_job?: Job | null;
}

/**
 * The audio track of a live caption: the user's microphone or the sound of the Mac (#472).
 */
export type CaptionTrack = "mic" | "system";

/**
 * One saved live caption of a meeting, exactly as shown during recording (ADR-0048).
 * Mirrors Rust's store::SavedLiveCaption. Saved translations use `caption_id` as
 * `source_id`. The unfinished line at Stop has `committed=false`.
 */
export interface SavedLiveCaption {
  caption_id: number;
  text: string;
  committed: boolean;
  /** Null for captions saved before the tracks were transcribed separately (#472). */
  track: CaptionTrack | null;
  start_ms: number | null;
  end_ms: number | null;
}

/** History row (#109). */
export interface RecordingRow {
  recording: Recording;
  segment_count: number;
  speaker_count: number;
  summary_count: number;
  latest_job: { kind: string; status: string; error: string | null } | null;
  /** Tags of the user. */
  tags: string[];
  /** IDs of the people of the speaker library who are linked to a speaker. */
  people: string[];
}

/** List state gives active work precedence over failures. */
export type RecordingState =
  | "processing"
  | "failed"
  | "untranscribed"
  | "noSpeech"
  | "summarized"
  | "transcribed";

/**
 * Allow transcription and include in the untranscribed filter.
 */
export function canStartTranscription(row: RecordingRow): boolean {
  const job = row.latest_job;
  const busy = !!job && (job.status === "pending" || job.status === "running");
  return !busy && row.segment_count === 0 && recordingState(row) !== "noSpeech";
}

export function recordingState(row: RecordingRow): RecordingState {
  const job = row.latest_job;
  if (job && (job.status === "pending" || job.status === "running")) return "processing";
  if (job && job.status === "failed") return "failed";
  if (row.segment_count === 0) {
    // VAD found no speech during transcription.
    return job && job.kind === "transcribe" && job.status === "done" ? "noSpeech" : "untranscribed";
  }
  return row.summary_count > 0 ? "summarized" : "transcribed";
}

/** Full-text search result. */
export interface SearchHit {
  recording: Recording;
  snippet: string;
  /** Only the note of the user has the words (#644). */
  in_note?: boolean;
}

/**
 * Persisted app settings mirror Rust.
 */
export interface Settings {
  /** Default to local generation with optional cloud support. */
  engine: "local" | "cloud";
  /** Cloud provider. */
  provider: "anthropic" | "openai";
  /** Blank model uses provider defaults. */
  model: string;
  /** Keep original audio by default. */
  save_recordings: boolean;
  /** Anonymous usage reporting is off by default. */
  send_usage: boolean;
  /** Notion parent page ID or URL. */
  notion_parent_id: string;
  /** Locale for UI, summaries, speaker labels and exports. */
  language: "" | "ja" | "en";
  /**
   * An unset transcription language follows the app and defaults to "ja".
   * Auto and mixed are no longer available (ADR-0051). Once the app language is set,
   * Rust maps "", "auto" and "mixed" to it and persists that choice on the next save.
   */
  transcribe_language: "" | "ja" | "en";
  /** Meeting notifications are opt-in. */
  auto_record_prompt: boolean;
  call_record_prompt: boolean;
  /** The keys that start and stop a recording from any app, such as "Control+Alt+KeyR". Empty: none. */
  record_shortcut: string;
  /**
   * Explicit local summary model (catalog file name). "" = automatic, chosen from the
   * Mac's memory and the models already on disk (ADR-0030). Distinct from the BYOK `model`.
   */
  local_summary_model: string;
  /** Offline Whisper model. Empty/unknown = turbo; live always uses turbo. */
  transcription_model: string;
  /** Model that tells speakers apart (ADR-0067). Empty/unknown = the standard way. */
  diarization_model: string;
  /** Name speakers whose voice clearly matches the speaker library (Issue #227, ADR-0058). */
  auto_name_speakers: boolean;
  /** Make minutes automatically after transcription, only with the local AI (ADR-0089). */
  auto_minutes: boolean;
  /** Where minutes are kept as Markdown files, empty for nowhere. Rust ignores a change made here. */
  minutes_folder: string;
  /** Terms Whisper should write correctly, top first: up to 100 of 50 characters (Issue #188, ADR-0059). */
  dictionary: string[];
  /** Type into other apps by voice while the shortcut is held (ADR-0065). */
  dictation_enabled: boolean;
  /** The keys to hold, such as "Control+Shift+Space". */
  dictation_shortcut: string;
  /** Play a sound when dictation starts to listen and when it stops. */
  dictation_sounds: boolean;
  /** Keep the dictated text, and its audio for three days (ADR-0072). */
  dictation_history: boolean;
  /** Type a new line where the user says "new line". */
  dictation_line_breaks: boolean;
  dictation_paragraphs: boolean;
  /** The user has been told that dictations are kept. */
  dictation_history_told: boolean;
}

/** One dictated text (ADR-0072). */
export interface Dictation {
  id: string;
  created_at: string;
  /** The app that the text was for. */
  app: string | null;
  text: string;
  /** False if the text could not be put into the app. */
  is_typed: boolean;
  /** The audio is deleted after three days, the text stays. */
  has_audio: boolean;
}

/**
 * The language Whisper gets for a new job: the chosen transcription language, else the saved app
 * language, else "ja". Mirrors Rust's `effective_transcribe_language` (ADR-0051).
 */
export const effectiveTranscribeLanguage = (s: Pick<Settings, "language" | "transcribe_language">): "ja" | "en" =>
  s.transcribe_language === "ja" || s.transcribe_language === "en"
    ? s.transcribe_language
    : s.language === "en" ? "en" : "ja";

/**
 * Keychain account for provider keys.
 */
export const byokKeyName = (provider: Settings["provider"]) => `byok_api_key_${provider}`;

/**
 * Keychain account for Notion.
 */
export const NOTION_TOKEN_KEY = "notion_token";

/**
 * Candidate Notion export page.
 */
/** Claude Desktop registration status. */
export type ClaudeDesktopStatus = "not_installed" | "not_connected" | "connected" | "other_command";

export interface ClaudeMcpStatus {
  desktop: ClaudeDesktopStatus;
  /** Absolute bundled MCP path. */
  command: string;
  /** Detect temporary or DMG launch paths. */
  temporary: boolean;
  /** Windows, app from the Microsoft Store: the user turned off the alias that Claude starts. */
  alias_off: boolean;
}

export interface NotionPage {
  id: string;
  title: string;
}

/**
 * Keychain account for Slack webhook.
 */
export const SLACK_WEBHOOK_KEY = "slack_webhook_url";

/**
 * Keychain account for the private iCal URL.
 */
export const CALENDAR_ICAL_KEY = "calendar_ical_url";

/**
 * Keychain account for Google OAuth.
 */
export const GOOGLE_OAUTH_ACCESS_KEY = "google_oauth_access";
export const GOOGLE_OAUTH_REFRESH_KEY = "google_oauth_refresh";
export const GOOGLE_TOKEN_EXPIRY_KEY = "google_token_expiry";

/**
 * Calendar event.
 */
export interface CalendarEvent {
  id: string;
  title: string;
  start: string;
  end: string | null;
  location: string | null;
  /** Whether the event is a meeting, and how it is held. */
  kind: EventKind;
  /** Recurring series ID, null for an event that happens once. */
  series: string | null;
  /** Names of the invited people, as suggestions for the participants (#518). */
  guests: string[];
}

export type EventKind = "online" | "in_person" | "none";

/**
 * Meeting identified by the scheduler as starting now.
 */
export interface StartingMeeting {
  id: string;
  title: string;
  start: string;
  /**
   * Local end timestamp without offset.
   */
  end: string | null;
  kind: EventKind;
  series: string | null;
  guests: string[];
  /** The app of a call that is not in the calendar (ADR-0081). Its title is empty. */
  app?: string | null;
}

/** The user's prompt choice for a recurring event (#500), and a series with its choice. */
export type EventChoice = "online" | "in_person" | "silent";
export interface SavedEventChoice {
  series: string;
  title: string;
  choice: EventChoice;
}

// Speaker colors
export interface SpeakerInk {
  text: string;
  bg: string;
  dot: string;
}

const SPEAKER_COLORS = 8;
export const SPEAKER_PALETTE: SpeakerInk[] = Array.from({ length: SPEAKER_COLORS }, (_, i) => ({
  text: `var(--spk-${i + 1}-text)`,
  bg: `var(--spk-${i + 1}-bg)`,
  dot: `var(--spk-${i + 1}-dot)`,
}));

/** Map speaker IDs to palette indices. */
export function speakerIndex(id: string): number {
  const n = /^S(\d+)$/.exec(id);
  const idx = n
    ? parseInt(n[1], 10) - 1
    : id.split("").reduce((a, c) => a + c.charCodeAt(0), 0);
  const len = SPEAKER_PALETTE.length;
  return ((idx % len) + len) % len;
}

export function speakerInk(id: string): SpeakerInk {
  return SPEAKER_PALETTE[speakerIndex(id)];
}

/**
 * List only speakers with assigned turns in export headers.
 *
 * Clusters can lose all overlapping turns in merge::assign_speakers. Manual corrections also leave empty speakers so users can undo them (#19).
 *
 * Keep all speakers in correction dialogs and SpeakerChips to allow reassignment.
 */
export function speakingSpeakerNames(detail: RecordingDetail): string[] {
  const spoke = new Set(
    detail.transcript.segments.map((x) => x.speaker_id).filter((x): x is string => !!x),
  );
  return (detail.speakers ?? [])
    .filter((s) => spoke.has(s.id))
    .map((s) => s.display_name ?? s.label);
}

/** Inline colors for speaker chips. */
export function speakerChipStyle(id: string | null): { color: string; background: string } {
  // Avoid person-specific colors for unknown speakers.
  if (id === null) return { color: "var(--color-sub)", background: "var(--spk-none-bg)" };
  const ink = speakerInk(id);
  return { color: ink.text, background: ink.bg };
}

/**
 * UI locale shared with i18n.
 */
export type Lang = Locale;

/** Default localized speaker label. */
export function speakerLabelFromId(id: string, lang: Lang): string {
  const n = /^S(\d+)$/.exec(id);
  if (!n) return id;
  return dicts[lang].format.speakerLabel(n[1]);
}

/** Resolve names with a localized fallback. */
export function speakerName(id: string, speakers: Speaker[] | undefined, lang: Lang): string {
  const sp = speakers?.find((s) => s.id === id);
  if (sp) return sp.display_name ?? sp.label;
  return speakerLabelFromId(id, lang);
}

/**
 * Find the active segment by playback time (#110).
 */
export function segmentAt(segments: Segment[], ms: number): number | null {
  let lo = 0;
  let hi = segments.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (segments[mid].start_ms <= ms) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found < 0 ? null : segments[found].idx;
}

/**
 * Match core segment text handling.
 */
export function normalizeSegmentText(text: string): string {
  return text
    .split(/[\r\n\v\f\x85\p{Zl}\p{Zp}]/u)
    .map((l) => l.trim())
    .filter((l) => l)
    .join(" ");
}

// Date and time formatting

/** Convert milliseconds to mm:ss timestamps. */
export function formatTimestamp(ms: number): string {
  const totalSec = Math.floor(ms / 1000);
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return `${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
}

/**
 * Elapsed seconds from recording start.
 *
 * Never count interval callbacks. They may be throttled.
 *
 * Compute from wall time and use intervals for repainting only.
 *
 * Handle null before capture starts.
 */
export function elapsedSeconds(startedAt: number | null, now: number): number {
  if (startedAt === null) return 0;
  return Math.max(0, Math.floor((now - startedAt) / 1000));
}

/** Use h:mm:ss for durations of at least an hour. */
export function formatDuration(ms: number): string {
  const totalSec = Math.floor(ms / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  if (h > 0) {
    return `${h}:${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
  }
  return `${m}:${s.toString().padStart(2, "0")}`;
}

/** Localized duration in hours and minutes. */
export function formatDurationHuman(ms: number, lang: Lang): string {
  const f = dicts[lang].format;
  const totalMin = Math.round(ms / 60000);
  if (totalMin < 60) return f.durationMin(totalMin);
  const h = Math.floor(totalMin / 60);
  const m = totalMin % 60;
  return m === 0 ? f.durationHour(h) : f.durationHourMin(h, m);
}

/** Map language to BCP 47 locale. */
const bcp47 = (lang: Lang) => (lang === "ja" ? "ja-JP" : "en-US");

/** Format UTC timestamps in the local zone and app language. */
export function formatDateTime(iso: string, lang: Lang): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(bcp47(lang), {
    year: "numeric",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/**
 * Display recording type and date for missing or default titles.
 */
// Default backend titles for untitled mic recordings and meetings.
const DEFAULT_TITLES = new Set(["録音", "Recording", "会議", "Meeting", "Mac の音声", "Mac audio", "PC の音声", "PC audio"]);

/** For a format: the year of a date outside the current year, and none in it. */
const otherYear = (d: Date, now: number, timeZone?: string): "numeric" | undefined => {
  const year = (x: Date | number) => new Intl.DateTimeFormat("en-US", { year: "numeric", timeZone }).format(x);
  return year(d) === year(now) ? undefined : "numeric";
};

export function recordingTitle(rec: Recording, lang: Lang, now: number = Date.now()): string {
  const title = rec.title?.trim();
  if (title && !DEFAULT_TITLES.has(title)) return title;
  const f = dicts[lang].format;
  const d = recordingStart(rec);
  const when = Number.isNaN(d.getTime())
    ? rec.created_at
    : d.toLocaleString(bcp47(lang), {
        year: otherYear(d, now),
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
  return f.untitledTitle(f.sourceKind[rec.source_type] ?? f.sourceKind.file, when);
}

/** History date including weekday, with the year outside the current one. */
export function formatDateWeekday(iso: string, lang: Lang, now: number = Date.now()): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const year = otherYear(d, now);
  if (lang === "ja") {
    const wd = d.toLocaleDateString("ja-JP", { weekday: "short" });
    return `${year ? `${d.getFullYear()}年` : ""}${d.getMonth() + 1}月${d.getDate()}日（${wd}）`;
  }
  return d.toLocaleDateString(bcp47(lang), {
    weekday: "short",
    month: "short",
    day: "numeric",
    year,
  });
}

/** The month in which a recording began, in the local zone, such as 2026-09. Null for an unreadable date. */
export function monthOf(rec: Pick<Recording, "created_at" | "duration_ms" | "source_type">): string | null {
  const d = recordingStart(rec);
  if (Number.isNaN(d.getTime())) return null;
  return `${d.getFullYear().toString().padStart(4, "0")}-${(d.getMonth() + 1).toString().padStart(2, "0")}`;
}

/** `recordingStart` in the form of `created_at`, which stays when it is unreadable. */
export function startOf(rec: Pick<Recording, "created_at" | "duration_ms" | "source_type">): string {
  const d = recordingStart(rec);
  return Number.isNaN(d.getTime()) ? rec.created_at : d.toISOString();
}

/** The name of a month from `monthOf`. */
export function formatMonth(month: string, lang: Lang): string {
  const [year, number] = month.split("-").map(Number);
  return new Date(year, number - 1, 1).toLocaleDateString(bcp47(lang), { year: "numeric", month: "long" });
}

/** The time of day in the local zone, such as 09:05. */
export function formatClock(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return `${d.getHours().toString().padStart(2, "0")}:${d.getMinutes().toString().padStart(2, "0")}`;
}

/** A day of a list: today, yesterday or the date. */
export function formatDay(iso: string, lang: Lang, now: number = Date.now()): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const midnight = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((midnight(new Date(now)) - midnight(d)) / 86_400_000);
  const f = dicts[lang].format;
  return days === 0 ? f.today : days === 1 ? f.yesterday : formatDateWeekday(iso, lang, now);
}

/** `created_at` of a recording made in the app is its end. A file has only that one time. */
export function recordingStart(rec: Pick<Recording, "created_at" | "duration_ms" | "source_type">): Date {
  const end = new Date(rec.created_at);
  return rec.source_type !== "file" && rec.duration_ms > 0 ? new Date(end.getTime() - rec.duration_ms) : end;
}

/**
 * Date and time of a recording for its header (Issue #469).
 *
 * created_at is the time of Stop, so a recording made in the app shows its start
 * (created_at - duration_ms) and its end on the date of the start. An imported file keeps the
 * one time it has. Meetings saved before #469 took created_at after mixing, so their span can be
 * late by that processing time; nothing tells those rows apart without a new column, which #469
 * leaves out. timeZone is for tests; the app uses the zone of the Mac.
 */
export function formatRecordingSpan(
  rec: Pick<Recording, "created_at" | "duration_ms" | "source_type">,
  lang: Lang,
  timeZone?: string,
  now: number = Date.now(),
): string {
  const end = new Date(rec.created_at);
  if (Number.isNaN(end.getTime())) return rec.created_at;
  const start = recordingStart(rec);
  const locale = bcp47(lang);
  const time = (d: Date) =>
    d.toLocaleTimeString(locale, { hour: "numeric", minute: "2-digit", timeZone }).replace(/ /g, " ");
  let date: string;
  const year = otherYear(start, now, timeZone);
  if (lang === "ja") {
    const part = (type: string) =>
      new Intl.DateTimeFormat(locale, { year: "numeric", month: "numeric", day: "numeric", weekday: "short", timeZone })
        .formatToParts(start)
        .find((p) => p.type === type)?.value;
    date = `${year ? `${part("year")}年` : ""}${part("month")}月${part("day")}日（${part("weekday")}）`;
  } else {
    date = start.toLocaleDateString(locale, { weekday: "short", month: "short", day: "numeric", year, timeZone });
  }
  const from = time(start);
  const to = time(end);
  return from === to ? `${date} ${from}` : `${date} ${from} – ${to}`;
}

/** Include the year outside the current year. */
export function formatDateShort(iso: string, lang: Lang): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const year = d.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return d.toLocaleDateString(bcp47(lang), { year, month: "long", day: "numeric" });
}

/**
 * Calendar start time with relative day.
 */
export function formatEventTime(start: string, lang: Lang): string {
  const d = new Date(start);
  if (Number.isNaN(d.getTime())) return start;
  const f = dicts[lang].format;
  const now = new Date();
  const dayOnly = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((dayOnly(d) - dayOnly(now)) / 86_400_000);
  const time = `${d.getHours().toString().padStart(2, "0")}:${d
    .getMinutes()
    .toString()
    .padStart(2, "0")}`;
  if (days === 0) return f.eventToday(time);
  if (days === 1) return f.eventTomorrow(time);
  if (days >= 2 && days <= 6) {
    return `${f.weekdays[d.getDay()]} ${time}`;
  }
  return `${d.getMonth() + 1}/${d.getDate()} ${time}`;
}
