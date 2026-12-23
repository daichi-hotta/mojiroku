// アプリ横断の状態（ルーティング + トースト）を提供するコンテキスト。
// 値は App.tsx が供給する。各ビューは useApp() で navigate / toast を得る。
import type { LiveSnapshot } from "./tauri";
import type { useLiveTranslation } from "./useLiveTranslation";
import type { TranslationTarget } from "./liveTranslation";
import { createContext, useContext } from "react";

export type ViewKind =
  | "home"
  | "recording"
  | "history"
  | "detail"
  | "settings"
  | "meeting"
  | "speakers"
  | "digest";

/** 設定の中の区分（左のたて並び）。連携は 2026-12 から設定の中にある。 */
export type SettingsSection = "general" | "models" | "integrations" | "privacy";

export interface Route {
  view: ViewKind;
  /** detail のとき表示する録音 id。digest のときはまとめを開いた録音の id。 */
  id?: string;
  /** settings のとき最初に開く区分（既定は一般）。 */
  section?: SettingsSection;
}

export type ToastKind = "info" | "success" | "error";

/** トーストに置くボタン（例: 完了した録音を「開く」）。 */
export interface ToastAction {
  label: string;
  onClick: () => void;
}

/**
 * 会議モードの録音状態（アプリ全体で共有）。
 * 録音実体はバックエンド（Tauri managed state）に常駐するため、画面遷移しても継続する。
 * MeetingView の mount/unmount からは独立させ、遷移で破棄されない（idle のときだけ開始画面）。
 */
export type MeetingStatus = "idle" | "capturing" | "stopping";

export interface MeetingState {
  status: MeetingStatus;
  /** capturing になった時刻（Date.now()）。経過時間はここから算出（遷移しても連続）。 */
  startedAt: number | null;
  /**
   * 保存時に使う録音タイトル（カレンダー予定名など）。null なら既定の「会議」/"Meeting"。
   * 開始から停止まで持ち回る（マイク録音が Route で title を運ぶのと同じ役割）。
   */
  title: string | null;
  /** 停止時に文字起こしせず音声だけ保存するか（会議画面の … メニュー・#224）。既定 false。 */
  recordOnly?: boolean;
  /** マイクを開かずシステム音声だけ録っているか（ホームの「自分の声は録音しない」・#349）。 */
  withoutMic?: boolean;
}

/**
 * マイク録音の状態（アプリ全体で共有）。録音中もほかの画面へ移れるよう、画面の外で持つ。
 * 停止の導線は録音画面だけ（サイドバーの「録音中」から戻る）。
 */
export interface MicSession {
  /** 録音を始めた時刻（Date.now()）。 */
  startedAt: number;
  /** 停止後の文字起こしに話者分離を行うか。 */
  diarize: boolean;
  /** 保存時に付ける予定タイトル（会議開始のお知らせから始めたとき）。 */
  title?: string;
  /** 停止時に文字起こしせず音声だけ保存するか（後から処理・ADR-0024 増分5）。録音中に切り替えられる。 */
  recordOnly: boolean;
  /**
   * 停止（または保存せずに終了）を押した時刻。確定を待つ間もここに残すので、画面を離れて戻っても
   * ボタンは押せないままで、経過時間も止まる。
   */
  stoppedAt?: number;
}

/** startMeeting の結果。denied は許可待ち（呼び出し側で誘導 UI を出す）。 */
export type MeetingStartResult = "started" | "denied" | "error";

export interface AppApi {
  route: Route;
  navigate: (route: Route) => void;
  /** 軽量トースト（2 秒で消える。ボタンつきは 6 秒）。 */
  toast: (message: string, kind?: ToastKind, action?: ToastAction) => void;
  /** サイドバーの「最近」を再取得（録音作成・削除後に呼ぶ）。 */
  refreshRecents: () => void;
  /** 会議モードの録音状態（idle/capturing/stopping）。 */
  meeting: MeetingState;
  /** マイク録音中ならその状態。録音していなければ null。 */
  mic: MicSession | null;
  setMic: (mic: MicSession | null) => void;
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
  /** 許可確認 → システム音声＋マイクのキャプチャ開始。画面遷移はしない。 */
  /** title を渡すとその名前で保存する（未指定なら既定の「会議」）。 */
  /** withoutMic ならマイクを録らない（ホームのスイッチだけが渡す）。 */
  startMeeting: (title?: string | null, withoutMic?: boolean) => Promise<MeetingStartResult>;
  /** 許可が無くて始められなかった会議の題名とマイクの有無（許可の画面から始めるとき用）。始まるか会議画面を離れると消える。 */
  peekDeniedMeeting: () => { title: string | null; withoutMic: boolean };
  /** 会議の開始処理中（許可確認〜録音開始）。この間はほかの録音を始めさせない。 */
  meetingStarting: boolean;
  /** 停止 → 文字起こし保存 → 詳細へ遷移。 */
  stopMeeting: () => Promise<void>;
  /** 録音中の会議を「音声だけ保存」にするか切り替える。 */
  setMeetingRecordOnly: (recordOnly: boolean) => void;
  /** 破棄（保存しない）。誤開始のやり直し用。 */
  discardMeeting: () => Promise<void>;
}

export const AppCtx = createContext<AppApi | null>(null);

export function useApp(): AppApi {
  const ctx = useContext(AppCtx);
  if (!ctx) throw new Error("useApp must be used within <AppCtx.Provider>");
  return ctx;
}
