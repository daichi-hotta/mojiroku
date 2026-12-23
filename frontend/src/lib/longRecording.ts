// Meeting duration guard polled by App.tsx.
export const LONG_WARN_SEC = 90 * 60;
export const AUTO_STOP_SEC = 3 * 60 * 60;

export interface LongRecordingState {
  warned: boolean;
  autoStopTried: boolean;
}

export type LongRecordingAction = "auto-stop" | "warn" | null;

export function longRecordingAction(sec: number, state: LongRecordingState): LongRecordingAction {
  if (sec >= AUTO_STOP_SEC) return state.autoStopTried ? null : "auto-stop";
  if (sec >= LONG_WARN_SEC && !state.warned) return "warn";
  return null;
}
