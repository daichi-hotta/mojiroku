// Global navigation and toast state.
import type { LiveSnapshot } from "./tauri";
import type { useLiveTranslation } from "./useLiveTranslation";
import type { TranslationTarget } from "./liveTranslation";
import type { ParticipantList } from "./participants";
import { createContext, useContext } from "react";

export type ViewKind =
  | "home"
  | "recording"
  | "history"
  | "detail"
  | "settings"
  | "meeting"
  | "speakers"
  | "dictation"
  | "digest";

/** Settings sections. */
export type SettingsSection = "general" | "models" | "integrations" | "privacy";

export interface Route {
  view: ViewKind;
  /** Recording ID for details and digest. */
  id?: string;
  /** The `idx` of the transcript line to show in the details (#38). */
  line?: number;
  /** Words to find in the transcript when the details open (#614). */
  find?: string;
  /** Open the note of the user, because only that has the words searched for (#644). */
  note?: boolean;
  /** Show only the recordings with this person of the speaker library in the history. */
  person?: { id: string; name: string };
  /** Initial settings section. */
  section?: SettingsSection;
}

export type ToastKind = "info" | "success" | "error";

/** Optional toast action. */
export interface ToastAction {
  label: string;
  onClick: () => void;
  /** Stays until it is used or closed, for an action that has to wait for other work. */
  keep?: boolean;
}

/**
 * The running recording, a meeting or only the microphone. It survives navigation.
 */
export type MeetingStatus = "idle" | "capturing" | "stopping";

export interface MeetingState {
  status: MeetingStatus;
  /** Set for a recording of only the microphone (#473): how it is transcribed after Stop. */
  micOnly?: { diarize: boolean };
  /** Capture start in Date.now() units. */
  startedAt: number | null;
  /** When Stop was pressed. */
  stoppedAt?: number;
  /**
   * Recording title, such as a calendar event.
   */
  title: string | null;
  /** Save audio without transcription on stop. */
  recordOnly?: boolean;
  /** The clock goes on, but silence takes the place of the sound (ADR-0091). */
  paused?: boolean;
  /** Capture system audio without opening the mic. */
  withoutMic?: boolean;
  /** Who takes part, saved on stop (#481). */
  participants?: ParticipantList;
  /** What the user writes during the recording, saved on stop (#644). */
  note?: string;
  /** The guests of the calendar event it was started from, offered as participants (#523). */
  guests?: string[];
}

/** How to start a recording of only the microphone. */
export interface MicOptions {
  /** Separate speakers after stopping. */
  diarize: boolean;
  /** Title of the calendar event, from the prompt or in progress at the start. */
  title?: string;
  /** Guests of that event, from the prompt. */
  guests?: string[];
  /** Defer transcription until later. */
  recordOnly?: boolean;
}

/** A meeting waiting for the permission, started again with the same values. */
export interface DeniedMeeting {
  title: string | null;
  withoutMic: boolean;
  guests: string[];
}

/** Meeting start result, including permission denial. */
/** "busy": another recording is about to start, so this one does not. */
export type MeetingStartResult = "started" | "denied" | "error" | "busy";

export interface AppApi {
  route: Route;
  navigate: (route: Route) => void;
  /** Show toasts for two seconds or six with an action. */
  /** Returns what takes the message away, for one that stays. */
  toast: (message: string, kind?: ToastKind, action?: ToastAction) => () => void;
  /** Refresh recents after recording changes. */
  refreshRecents: () => void;
  /** The running recording. */
  meeting: MeetingState;
  /** What records or starts to at this moment, for work that goes on after its page was left. */
  recordingNow: () => "mic" | "meeting" | null;
  /**
   * Record only the microphone and open the recording. Without a title, the calendar event in
   * progress names it. False if it did not start; the reason is shown.
   */
  startMic: (options: MicOptions) => Promise<boolean>;
  /** Goes up when the prompt silences an event, so that an open list of them reads again. */
  silencedCount: number;
  liveSnapshot: LiveSnapshot | null;
  translation: ReturnType<typeof useLiveTranslation>;
  translationTarget: TranslationTarget;
  setTranslationTarget: (target: TranslationTarget) => void;
  /**
   * The transcription language of the current meeting, read when it started and changed by
   * the switch on the meeting screen (#357). null before the first meeting, or when Settings
   * could not be read.
   */
  meetingLanguage: TranslationTarget | null;
  /** Follows a language change of the running meeting, and moves the translation target off it. */
  applyMeetingLanguage: (language: TranslationTarget) => void;
  /** The switch on Home that leaves the mic out. It goes back when Home is left. */
  withoutMic: boolean;
  setWithoutMic: (withoutMic: boolean) => void;
  /** Check permissions before capturing system and mic audio. */
  /** Use the supplied title when saving. */
  /** Only home sets withoutMic for system audio alone. */
  /** `guests` come from the calendar event the title is from. */
  startMeeting: (title?: string | null, withoutMic?: boolean, guests?: string[]) => Promise<MeetingStartResult>;
  /** Retain title, mic choice and guests through permission retries until start or exit. */
  peekDeniedMeeting: () => DeniedMeeting;
  /** Block competing starts while checking permissions and starting. */
  meetingStarting: boolean;
  /** Stop, save transcript and open details. */
  stopMeeting: () => Promise<void>;
  /** Toggle audio-only mode for this meeting. */
  setMeetingRecordOnly: (recordOnly: boolean) => void;
  setMeetingParticipants: (participants: ParticipantList) => void;
  setMeetingNote: (note: string) => void;
  pauseMeeting: (paused: boolean) => Promise<void>;
  /** Discard accidental recordings without saving. */
  discardMeeting: () => Promise<void>;
}

export const AppCtx = createContext<AppApi | null>(null);

export function useApp(): AppApi {
  const ctx = useContext(AppCtx);
  if (!ctx) throw new Error("useApp must be used within <AppCtx.Provider>");
  return ctx;
}
