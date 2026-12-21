// 会議録音の長尺ガード（App.tsx が 5 秒ごとに呼ぶ）。90 分で一度だけ警告、3 時間で一度だけ自動停止。
// 自動停止の保存が断られて録音が続いた後（translation.history_invalid）に、同じ録音で 5 秒ごとに
// 停止を繰り返さないよう、自動停止も一度きりにする。その後はユーザーが自分で止める。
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
