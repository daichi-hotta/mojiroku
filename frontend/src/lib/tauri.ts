import type { SavedLiveTranslation } from "./liveTranslation";
// Typed Tauri commands and events.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import type {
  AskAnswer,
  AskedMeeting,
  MeetingsAnswer,
  CalendarEvent,
  ClaudeMcpStatus,
  CustomTemplate,
  Dictation,
  EventChoice,
  Job,
  JobUpdate,
  NotionPage,
  OpenActionItem,
  Progress,
  Recording,
  RecordingDetail,
  RecordingRow,
  CaptionTrack,
  SavedLiveCaption,
  SearchHit,
  SeriesDigest,
  Settings,
  SavedEventChoice,
  SourceType,
  Speaker,
  StartJobResult,
  StartingMeeting,
  Summary,
  SummaryTemplate,
  Transcript,
} from "./types";
import { isMeetingSource } from "./types";

// Commands

export const health = () => invoke<string>("health");

/** Resolve the summary model for this device.
 * Read from the backend instead of hardcoding a label. */
export type SummaryModelInfo = {
  /**
   * What automatic picks (model already on disk first, then tier). Runs when
   * `settings.local_summary_model` is "" and is shown the moment the user switches back
   * to automatic. A full entry because auto may resolve to a model not in `choices`.
   */
  auto: SummaryModelChoice;
  /** Switch targets: adopted models only, in ascending tier order. */
  choices: SummaryModelChoice[];
};
export type SummaryModelChoice = {
  file: string;
  label: string;
  size: string;
  downloaded: boolean;
  tier: "small" | "medium" | "large";
  /** Above this Mac's tier. Still selectable, but the UI attaches a warning (Issue #30). */
  exceeds_tier: boolean;
};
export const summaryModelInfo = () => invoke<SummaryModelInfo>("summary_model_info");

export type TranscriptionModelInfo = {
  default_file: string;
  live_ready: boolean;
  choices: { file: string; engine: "whisper" | "cohere"; label: string; size: string; downloaded: boolean }[];
};
export const transcriptionModelInfo = () => invoke<TranscriptionModelInfo>("transcription_model_info");
export const downloadLiveTranscriptionModels = () => invoke<void>("download_live_transcription_models");

/**
 * Save the source file before transcribing.
 */
export const transcribeFile = (path: string, diarize: boolean, recordOnly = false) =>
  invoke<StartJobResult>("transcribe_file", { path, diarize, recordOnly });

/** Start mic capture on the default cpal device. */
export const startMicRecording = () => invoke<void>("start_mic_recording");
/** Leave out the sound of the running recording, or take it in again (ADR-0091). */
export const pauseRecording = (paused: boolean) => invoke<void>("pause_recording", { paused });
/** How long the sound of the running recording is by now, in ms. */
export const recordingPosition = () => invoke<number>("recording_position");
/** Discard mic recording (#113). */
export const cancelMicRecording = () => invoke<void>("cancel_mic_recording");

/**
 * Stop capture and save WAV before transcription.
 */
export const stopMicRecording = (
  diarize: boolean,
  title?: string | null,
  translations: SavedLiveTranslation[] = [],
  recordOnly = false,
  participants: string[] = [],
  note = "",
) =>
  invoke<StartJobResult>("stop_mic_recording", {
    diarize,
    title: title ?? null,
    translations,
    recordOnly,
    participants,
    note,
  });

/** Generate summaries locally or via a provider. With `automatic`, only with the local AI: otherwise it
 * rejects as cancelled. It also stops when the user needs the heavy work for something else (ADR-0089). */
export const summarize = (transcript: Transcript, recordingId: string, templateId: string, automatic = false) =>
  invoke<SavedSummary>("summarize", { transcript, recordingId, templateId, automatic });

/** Result of summarize. */
/** `undo`: a version before it is kept. */
export type SavedSummary = Summary & { summary_id: number; undo: boolean };

/** Save minutes corrected by hand (#591). Refused when `before` is no longer the saved text. */
export const editSummary = (recordingId: string, templateId: string, before: string, content: string) =>
  invoke<SavedSummary>("edit_summary", { recordingId, templateId, before, content });

/** What `summarize` rejects with after `cancelSummarize` (Issue #223). Not an error to show. */
export const SUMMARIZE_CANCELLED = "summarize.cancelled";
/** Automatic minutes made room for other work. `AutoMinutes` starts them again. */
const SUMMARIZE_GAVE_WAY = "summarize.gave_way";
export const gaveWay = (e: unknown) => String(e) === SUMMARIZE_GAVE_WAY;
export const isSummarizeCancelled = (e: unknown) => String(e) === SUMMARIZE_CANCELLED || gaveWay(e);

/** Cancel generation without saving. */
export const cancelSummarize = (recordingId: string) => invoke<boolean>("cancel_summarize", { recordingId });

/** Ask the local model about a recording (#37). */
export const askRecording = (recordingId: string, question: string) =>
  invoke<AskAnswer>("ask_recording", { recordingId, question });

/** Answers from the minutes of these recordings, the oldest first. */
export const askMeetings = (meetings: AskedMeeting[], question: string) =>
  invoke<MeetingsAnswer>("ask_meetings", { meetings, question });

/** What `askRecording` and `askMeetings` reject with after `cancelAsk`. Not an error to show. */
export const ASK_CANCELLED = "ask.cancelled";
export const isAskCancelled = (e: unknown) => String(e) === ASK_CANCELLED;

/** Cancel a question. Return false if idle. */
export const cancelAsk = (recordingId: string) => invoke<boolean>("cancel_ask", { recordingId });

/** Undo regeneration by restoring the previous version.
 * Skip if a later generation replaced summaryId. */
export const restorePreviousSummary = (recordingId: string, templateId: string, summaryId: number) =>
  invoke<Summary | null>("restore_previous_summary", { recordingId, templateId, summaryId });

// Summary templates
export const listSummaryTemplates = () =>
  invoke<{ builtin: SummaryTemplate[]; custom: CustomTemplate[] }>("list_summary_templates");
export const addSummaryTemplate = (name: string, prompt: string) =>
  invoke<CustomTemplate>("add_summary_template", { name, prompt });
export const updateSummaryTemplate = (id: string, name: string, prompt: string) =>
  invoke<CustomTemplate>("update_summary_template", { id, name, prompt });
export const deleteSummaryTemplate = (id: string) => invoke<void>("delete_summary_template", { id });

/** Newest recordings first. */
export const listRecordings = () => invoke<Recording[]>("list_recordings");

/** Include recording status (#109). */
export const listRecordingRows = () => invoke<RecordingRow[]>("list_recording_rows");

/** FTS5 title and body search. */
export const searchRecordings = (query: string) =>
  invoke<SearchHit[]>("search_recordings", { query });

/** Load recording details and transcript. */
export const getRecording = (id: string) =>
  invoke<RecordingDetail | null>("get_recording", { id });

/** Delete recording and related data via cascading foreign keys. */
export const deleteRecording = (id: string) => invoke<void>("delete_recording", { id });

/** Bytes of saved audio per recording, the largest first (#626). */
export const listRecordingAudio = () =>
  invoke<{ recordingId: string; bytes: number }[]>("list_recording_audio");

/** Delete only the audio; the transcript and the minutes stay. Returns the bytes freed. */
export const deleteRecordingAudio = (id: string) => invoke<number>("delete_recording_audio", { id });

// Background jobs (ADR-0024)

/**
 * Queue transcription or a rerun.
 */
export const transcribeRecording = (recordingId: string, diarize: boolean) =>
  invoke<StartJobResult>("transcribe_recording", { recordingId, diarize });

/**
 * Queue speaker separation for an existing recording.
 */
export const diarizeRecording = (recordingId: string) =>
  invoke<StartJobResult>("diarize_recording", { recordingId });

/** List active and failed jobs. */
export const listJobs = () => invoke<Job[]>("list_jobs");

/** Cancel pending work. */
export const cancelJob = (jobId: string) => invoke<boolean>("cancel_job", { jobId });

/** Blank titles restore Untitled. */
/** Generate and save a title from the transcript (#4). */
export const generateTitle = (recordingId: string) =>
  invoke<string>("generate_title", { recordingId });

export const renameRecording = (id: string, title: string | null) =>
  invoke<void>("rename_recording", { id, title: title?.trim() || null });

/**
 * Resolve the playback asset URL.
 */
/** Check the 16 GB live translation requirement. */
export const liveTranslationSupported = () => invoke<boolean>("live_translation_supported");

export const recordingAudioSrc = async (id: string): Promise<string | null> => {
  const path = await invoke<string | null>("recording_audio_src", { id });
  const cut = cuts.get(id);
  return path ? convertFileSrc(path) + (cut ? `?cut=${cut}` : "") : null;
};
/** How often a passage was taken out. Without another address the player would go on with the sound it has. */
const cuts = new Map<string, number>();

/** Silence the audio of these times (null: to its end) and delete the lines in them, `lines` of them. It cannot be undone (ADR-0095). */
export const removePassage = async (recordingId: string, startMs: number, endMs: number | null, lines: number): Promise<void> => {
  const soundChanged = () => cuts.set(recordingId, (cuts.get(recordingId) ?? 0) + 1);
  try {
    await invoke<void>("remove_passage", { recordingId, startMs, endMs, lines });
    soundChanged();
  } catch (e) {
    // Some or all of the files can be silent then. Any other refusal changed nothing.
    if (/^error\.passage\.(audio|half|lines)/.test(String(e))) soundChanged();
    throw e;
  }
};

/**
 * Reassign one segment manually.
 *
 * changed indicates an actual reassignment.
 */
export const setSegmentSpeaker = (
  recordingId: string,
  segmentIdx: number,
  speakerId: string | null,
) =>
  invoke<{ changed: boolean; removed_speaker_id: string | null }>("set_segment_speaker", {
    recordingId,
    segmentIdx,
    speakerId,
  });

/**
 * Move one turn to a new speaker.
 */
export const setSegmentNewSpeaker = (recordingId: string, segmentIdx: number) =>
  invoke<Speaker>("set_segment_new_speaker", { recordingId, segmentIdx });

/**
 * Edit a single transcript segment.
 */
export const updateSegmentText = (recordingId: string, segmentIdx: number, text: string) =>
  invoke<boolean>("update_segment_text", { recordingId, segmentIdx, text });

/**
 * Edit several transcript segments, all or none, and get the number that changed. Refused with
 * `error.segment.changed` when a line no longer has the text `before`; swap the two to undo (#617).
 */
export const updateSegmentTexts = (recordingId: string, edits: { idx: number; before: string; after: string }[]) =>
  invoke<number>("update_segment_texts", { recordingId, edits });

/**
 * Toggle task completion.
 */
export const setActionItemDone = (recordingId: string, templateId: string, index: number, text: string, done: boolean) =>
  invoke<void>("set_action_item_done", { recordingId, templateId, index, text, done });

/** Open tasks across all recordings. */
export const listOpenActionItems = () => invoke<OpenActionItem[]>("list_open_action_items");

/** Decisions and open tasks for this recording's series. */
export const seriesDigest = (recordingId: string) => invoke<SeriesDigest | null>("series_digest", { recordingId });

/** The `idx` of the transcript line that a decision or a to-do comes from, null when none fits (#38). */
export const sourceLine = (recordingId: string, item: string) =>
  invoke<number | null>("source_line", { recordingId, item });

/** Rename the cluster or pass null to reset. */
export const renameSpeaker = (
  recordingId: string,
  speakerId: string,
  displayName: string | null,
) => invoke<void>("rename_speaker", { recordingId, speakerId, displayName });

/** Join two speakers who are one person: `from` goes away and `into` stays (#602). */
export const mergeSpeakers = (recordingId: string, from: string, into: string) =>
  invoke<void>("merge_speakers", { recordingId, from, into });

// Cross-meeting voiceprint library (ADR-0018)

/** Local speaker profile. */
export interface LibrarySpeaker {
  id: string;
  name: string;
  identified_count: number;
}

/** Suggested library match for a recorded speaker. */
export interface SpeakerMatchSuggestion {
  speaker_id: string;
  linked_library_id: string | null;
  top_library_id: string | null;
  top_name: string | null;
  confidence: number | null;
  margin: number | null;
  below_enroll_gate: boolean;
}

/** List profiles by name with link counts. */
export const listSpeakerLibrary = () =>
  invoke<LibrarySpeaker[]>("list_speaker_library");

/** Register a person and return the new ID. */
export const addSpeakerToLibrary = (name: string) =>
  invoke<string>("add_speaker_to_library", { name });

/** Rename a library profile. */
export const renameSpeakerLibrary = (id: string, name: string) =>
  invoke<void>("rename_speaker_library", { id, name });

/** Delete a profile and cascade to its links. */
export const deleteSpeakerLibrary = (id: string) =>
  invoke<void>("delete_speaker_library", { id });

/** Suggest library matches for each recorded speaker. */
export const identifySpeakers = (recordingId: string) =>
  invoke<SpeakerMatchSuggestion[]>("identify_speakers", { recordingId });

/** Link a recording speaker to a library profile. */
export const linkSpeaker = (
  recordingId: string,
  speakerId: string,
  libraryId: string,
  confidence: number,
) => invoke<void>("link_speaker", { recordingId, speakerId, libraryId, confidence });

/** Reject a match, clear its name and prevent automatic reassignment. */
export const rejectSpeakerMatch = (recordingId: string, speakerId: string) =>
  invoke<void>("reject_speaker_match", { recordingId, speakerId });

/** Unlink a recorded speaker. */
export const unlinkSpeaker = (recordingId: string, speakerId: string) =>
  invoke<void>("unlink_speaker", { recordingId, speakerId });

// Settings and secrets

/** Read saved settings or defaults, excluding secrets. */
export const getSettings = () => invoke<Settings>("get_settings");

/** Persist to settings.json. */
export const setSettings = (settings: Settings) =>
  invoke<void>("set_settings", { settings });
/** Changes the terms from the list `before` to `after`; `setSettings` leaves them alone. Returns the saved ones, also with what a backup brought meanwhile. */
export const changeTerms = (before: string[], after: string[]) => invoke<string[]>("change_terms", { before, after });

/** Save credentials in Keychain. */
export const setSecret = (name: string, value: string) =>
  invoke<void>("set_secret", { name, value });

/** Delete credentials idempotently. */
export const deleteSecret = (name: string) => invoke<void>("delete_secret", { name });

/** Check credential presence without exposing values. */
export const hasSecret = (name: string) => invoke<boolean>("has_secret", { name });

/**
 * Export text via a native save dialog.
 */
export const exportTextFile = (
  defaultName: string,
  ext: string,
  filterName: string,
  content: string,
) => invoke<boolean>("export_text_file", { defaultName, ext, filterName, content });

/**
 * Save a Word file via a native save dialog. `documentBody` is the inner XML of `<w:body>`
 * without `<w:sectPr>`. False when the dialog was cancelled.
 */
export const exportDocx = (
  defaultName: string,
  documentBody: string,
  title: string,
  lang: "ja" | "en",
) => invoke<boolean>("export_docx", { defaultName, documentBody, title, lang });

/**
 * Available WAV export tracks.
 */
export type AudioExportKind = "recording" | "mixed" | "mic" | "system";
export type AudioExports = { kinds: AudioExportKind[]; notWav: boolean; canCut: boolean };
/** Whether the work finds the files it reads. A meeting is transcribed from its tracks, not from the mix for playback. */
export function audioServes(work: "transcribe" | "diarize", source: SourceType, { kinds, notWav }: AudioExports): boolean {
  if (!isMeetingSource(source)) return kinds.length > 0 || notWav;
  return kinds.includes("system") || (work === "transcribe" && source === "live" && kinds.includes("mic"));
}
export const recordingAudioExports = (id: string) =>
  invoke<AudioExports>("recording_audio_exports", { id });

/** Export WAV via a native save dialog. */
export const exportRecordingAudio = (id: string, kind: AudioExportKind, defaultName: string) =>
  invoke<boolean>("export_recording_audio", { id, kind, defaultName });

/**
 * Send minutes and transcript to Notion.
 */
export const exportToNotion = (recordingId: string) =>
  invoke<string>("export_to_notion", { recordingId });

/**
 * List accessible Notion destinations.
 */
export const notionAccessiblePages = () =>
  invoke<NotionPage[]>("notion_accessible_pages");

/**
 * Post summaries to the configured Slack webhook.
 */
export const exportToSlack = (recordingId: string) =>
  invoke<void>("export_to_slack", { recordingId });

/**
 * Fetch events from a private iCal URL in Keychain.
 */
export const listCalendarEvents = () => invoke<CalendarEvent[]>("list_calendar_events");

/** Retrieve recent meeting prompts. */
export const getPendingMeeting = () =>
  invoke<StartingMeeting | null>("get_pending_meeting");

/** Clear the prompt of an event after recording or dismissal. Another one that started since stays. */
export const clearPendingMeeting = (id: string) => invoke<void>("clear_pending_meeting", { id });

/** Save or replace the prompt choice for a recurring event. */
export const rememberEventChoice = (series: string, title: string, choice: EventChoice) =>
  invoke<void>("remember_event_choice", { series, title, choice });

/** Recurring events with a saved choice, newest first. */
export const listEventChoices = () => invoke<SavedEventChoice[]>("list_event_choices");

/** Forget the choice so the rules decide again. */
export const forgetEventChoice = (series: string) => invoke<void>("forget_event_choice", { series });

/**
 * The title and the guests of the calendar event in progress.
 *
 * Only Rust decides whether the event is ongoing.
 */
export const resolveCurrentEvent = () =>
  invoke<Pick<CalendarEvent, "title" | "guests"> | null>("resolve_current_event");

/**
 * Connect a service via loopback OAuth.
 */
export const oauthConnect = (provider: "slack" | "google" | "notion") =>
  invoke<void>("oauth_connect", { provider });

// Claude MCP integration (#199)

/** Bundled MCP path and Claude configuration. */
export const claudeMcpStatus = () => invoke<ClaudeMcpStatus>("claude_mcp_status");

/** Register mojiroku-mcp with Claude Desktop. */
export const connectClaudeDesktop = () => invoke<void>("connect_claude_desktop");

/** Remove mojiroku-mcp from Claude Desktop. */
export const disconnectClaudeDesktop = () => invoke<void>("disconnect_claude_desktop");

// Dictation into other apps (ADR-0065)

/** What dictation has and still needs. */
export interface DictationStatus {
  /** The saved keys work. They do not if macOS refused them when mojiroku started. */
  shortcut: boolean;
  /** macOS lets mojiroku paste into every other app. */
  accessibility: boolean;
  /** macOS shows no dialog for it. The user has to add mojiroku to a list. */
  access_by_hand: boolean;
  /** The user has not forbidden the microphone. */
  microphone: boolean;
  speech_model: boolean;
}
export const dictationStatus = () => invoke<DictationStatus>("dictation_status");

/**
 * Lead the user to the list of apps that may type into others. Where macOS shows no dialog, a small
 * window beside System Settings shows what to click there.
 */
export const requestDictationAccess = () => invoke<void>("request_dictation_access");

/** What macOS shows while the user allows mojiroku. */
export interface AccessGuide {
  /** The name of the app, with ".app" if the user's Finder shows that. */
  app_name: string;
  /** The language of System Settings. It may be another than that of mojiroku. */
  mac_language: "ja" | "en";
}
export const accessGuide = () => invoke<AccessGuide>("access_guide");
/** Close the small window. */
export const closeAccessGuide = () => invoke<void>("close_access_guide");
/** A click in the small window takes the keyboard from System Settings. This gives it back. */
export const returnToSystemSettings = () => invoke<void>("return_to_system_settings");

/** Rust sends this many dictations at a time. */
export const DICTATION_PAGE = 50;
/** The newest first, those before the dictation `before` if it is given. */
export const listDictations = (search: string, before: string | null = null) =>
  invoke<Dictation[]>("list_dictations", { search, before });
export const countDictations = () => invoke<number>("count_dictations");
export const correctDictation = (id: string, text: string) => invoke<void>("correct_dictation", { id, text });
export const deleteDictation = (id: string) => invoke<void>("delete_dictation", { id });
export const deleteAllDictations = () => invoke<void>("delete_all_dictations");
/** A second transcript of the audio. The entry keeps its text until `correctDictation`. */
export const transcribeDictationAgain = (id: string) => invoke<string>("transcribe_dictation_again", { id });
export const cancelDictationAgain = (id: string) => invoke<void>("cancel_dictation_again", { id });
/** Null once the audio is deleted. */
export const dictationAudioSrc = async (id: string): Promise<string | null> => {
  const path = await invoke<string | null>("dictation_audio_src", { id });
  return path ? convertFileSrc(path) : null;
};

// Meeting capture (ADR-0017)

/**
 * Check system audio capture permission.
 */
export const checkSystemAudioPermission = () =>
  invoke<boolean>("check_system_audio_permission");

/**
 * Capture local mic and remote system audio.
 */
export const startMeetingRecording = (withoutMic = false) =>
  invoke<void>("start_meeting_recording", { withoutMic });

/** Changes the transcription language of the running meeting from now on; Settings stay as they are (#357). */
export const setMeetingLanguage = (language: "ja" | "en") => invoke<void>("set_meeting_language", { language });

/** The transcription language of the running meeting, or null when no meeting runs. */
export const getMeetingLanguage = () => invoke<"ja" | "en" | null>("meeting_language");

/** Stop and discard without transcription. */
export const cancelMeetingRecording = () => invoke<void>("cancel_meeting_recording");

/**
 * Save both tracks as WAV on stop.
 */
export const stopMeetingRecording = (
  title?: string | null,
  translations: SavedLiveTranslation[] = [],
  recordOnly = false,
  participants: string[] = [],
  note = "",
) =>
  invoke<StartJobResult>("stop_meeting_recording", { title: title ?? null, translations, recordOnly, participants, note });

export const listLiveTranslations = (id: string) =>
  invoke<SavedLiveTranslation[]>("list_live_translations", { id });

/** The live transcript saved with a meeting (ADR-0048). Separate from the final transcript. */
export const listLiveCaptions = (id: string) =>
  invoke<SavedLiveCaption[]>("list_live_captions", { id });

/** The people who took part in a recording, in their order (Issue #489). */
export const getParticipants = (recordingId: string) =>
  invoke<string[]>("get_participants", { recordingId });

/** Replace the whole list. Resolves with the cleaned names (trimmed, without repeats). */
export const setParticipants = (recordingId: string, names: string[]) =>
  invoke<string[]>("set_participants", { recordingId, names });

/** The tags of a recording. */
export const getTags = (recordingId: string) => invoke<string[]>("get_tags", { recordingId });
/** Returns the tags as saved: a tag used elsewhere takes the spelling it has there. */
/** Puts one tag on or takes it off. Returns all tags of the recording. */
export const setTag = (recordingId: string, tag: string, on: boolean) => invoke<string[]>("set_tag", { recordingId, tag, on });
/** Every tag in use, the most used first. */
export const listTags = () => invoke<string[]>("list_tags");

/** What the user wrote to a recording, empty without a note (Issue #644). */
export const getRecordingNote = (recordingId: string) => invoke<string>("get_recording_note", { recordingId });

/** Replace the whole note. A text of only white space removes it. */
export const setRecordingNote = (recordingId: string, content: string) =>
  invoke<void>("set_recording_note", { recordingId, content });

// Events

/**
 * Subscribe to Tauri events.
 */
export function useTauriEvent<T>(event: string, handler: (payload: T) => void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    let active = true;
    const unlistenP = listen<T>(event, (e) => {
      if (active) ref.current(e.payload);
    });
    return () => {
      active = false;
      unlistenP.then((un) => un());
    };
  }, [event]);
}

/** Summary progress */
export const useSummarizeProgress = (handler: (p: Progress) => void) =>
  useTauriEvent<Progress>("summarize://progress", handler);

/** Question progress */
export const onAskProgress = (handler: (p: Progress) => void) =>
  listen<Progress>("ask://progress", (e) => handler(e.payload));

/** The progress of a second transcript. `recording_id` is the id of the dictation. */
export const useDictationAgainProgress = (handler: (p: Progress) => void) =>
  useTauriEvent<Progress>("dictations://again", handler);

/** The keys of dictation went down (true) or up. */
export const useDictationKey = (handler: (down: boolean) => void) => useTauriEvent<boolean>("dictation://key", handler);

/** A dictation was added. The event carries no text. */
export const useDictationsChanged = (handler: () => void) => useTauriEvent<null>("dictations://changed", handler);

/**
 * Background job updates (ADR-0024)
 */
export const useJobUpdate = (handler: (u: JobUpdate) => void) =>
  useTauriEvent<JobUpdate>("job://update", handler);

/** Live transcript line. Committed lines are final. */
export interface LiveLine {
  id: number;
  text: string;
  committed: boolean;
  /** The language the line was decoded in. */
  language?: "ja" | "en" | null;
  /** Whose voice it is: the microphone or the sound of the Mac. */
  track: CaptionTrack;
  /** When it was said, on one clock for both tracks. */
  start_ms: number;
}

/**
 * Live meeting transcript updates.
 */
export interface LiveSnapshot {
  session_id: string;
  lines: LiveLine[];
}

export const useMeetingLiveSnapshot = (handler: (snapshot: LiveSnapshot) => void) =>
  useTauriEvent<LiveSnapshot>("meeting://live", handler);

export const useMeetingLive = (handler: (lines: LiveLine[]) => void) =>
  useMeetingLiveSnapshot((p) => handler(p.lines));

/**
 * Scheduled meeting start notification (ADR-0026).
 */
export const useMeetingStarting = (handler: (m: StartingMeeting) => void) =>
  useTauriEvent<StartingMeeting>("meeting://starting", handler);

/** A click on the entry of the menu bar icon that starts (true) or stops a recording (#630). */
export const useTrayRecord = (handler: (start: boolean) => void) => useTauriEvent<boolean>("tray://record", handler);

/** A click on the entry beside it that pauses (true) or resumes the running recording (ADR-0091). */
export const useTrayPause = (handler: (paused: boolean) => void) => useTauriEvent<boolean>("tray://pause", handler);

/** Tells Rust that a screen waits for keys to choose, or does so no longer. */
export const askForKeys = (ask: boolean) => invoke<void>("ask_for_keys", { ask });

/** Meanwhile, pressed keys that already have a purpose come this way, because the web view never sees them. */
export const useRegisteredKeys = (handler: (keys: string) => void) => useTauriEvent<string>("shortcuts://pressed", handler);

export interface MadeBackup {
  /** The name of its folder. */
  name: string;
  /** Why the terms or the summary templates are not in it. */
  problems: string[];
}
/** Asks for a place and makes a backup there. Null when the user cancelled. */
export const makeBackup = (audio: boolean) => invoke<MadeBackup | null>("make_backup", { audio });
export interface MissingHere {
  recordings: number;
  /** Those of them whose audio is not in the backup. */
  withoutAudio: number;
  terms: number;
  templates: number;
  /** Those for which the app has no room. */
  termsLeft: number;
  templatesLeft: number;
  /** The terms and templates of the backup cannot be read. */
  wordsDamaged: boolean;
  /** Some could not be read when the backup was made, so they are not in it. */
  wordsIncomplete: boolean;
  /** Why terms or templates of the backup cannot be compared with those here. They are not counted. */
  problems: string[];
}
/** What came back beside the recordings. `problems`: why terms or templates did not. */
export type RestoredWords = Pick<MissingHere, "terms" | "templates" | "termsLeft" | "templatesLeft" | "problems">;
/** Asks for a backup. How much of it is not here, or null when the user cancelled. */
export const openBackup = () => invoke<MissingHere | null>("open_backup");
/** Brings back what `openBackup` found, the recordings first. */
export const restoreBackup = () => invoke<RestoredWords>("restore_backup");
export const closeBackup = () => invoke<void>("close_backup");
export const stopBackup = () => invoke<boolean>("stop_backup");
export const onBackupProgress = (handler: (p: Progress) => void) =>
  listen<Progress>("backup://progress", (e) => handler(e.payload));

/** Asks for the folder that keeps the minutes. Null when the user cancelled. */
export const chooseMinutesFolder = () => invoke<string | null>("choose_minutes_folder");
export const forgetMinutesFolder = () => invoke<void>("forget_minutes_folder");
/** Remembers that the file of a recording has to be written. Only `newMinutes` makes a file where there is none. */
export const oweMinutesFile = (recordingId: string, newMinutes: boolean) =>
  invoke<void>("owe_minutes_file", { recordingId, newMinutes });
/** The recordings whose file has to be written. */
/** `revision`: the text read after this has every change up to it. `date`: the day in the name of its file. */
export interface OwedMinutes {
  recording_id: string;
  revision: number;
  date: string | null;
}
export const owedMinutesFiles = () => invoke<OwedMinutes[]>("owed_minutes_files");
/** Brings the file of a recording up to date. `date`: YYYY-MM-DD, for the name of a new file. Whether the folder has it now. */
export const saveMinutesFile = (recordingId: string, revision: number, date: string, content: string) =>
  invoke<boolean>("save_minutes_file", { recordingId, revision, date, content });

/** Whether macOS gives the app the saved keys that start and stop a recording. */
export const recordShortcutWorks = () => invoke<boolean>("record_shortcut_works");

/** What these entries offer now. */
export const setTrayRecording = (recording: boolean, paused: boolean, enabled: boolean) =>
  invoke<void>("set_tray_recording", { recording, paused, enabled });

/** The call of a prompt is over (ADR-0081). Its payload is the id of that prompt. */
export const useCallOver = (handler: (id: string) => void) => useTauriEvent<string>("meeting://call-over", handler);
