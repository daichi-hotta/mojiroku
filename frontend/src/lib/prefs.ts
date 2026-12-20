// この Mac だけの小さな表示設定（#115）。localStorage が使えないときは既定値で動く。
const DIARIZE_KEY = "mojiroku.diarizeByDefault";
const SIDEBAR_KEY = "mojiroku.sidebarCollapsed";
// 開いている翻訳パネルは翻訳も始める。前の "mojiroku.translationPanelOpen" は「帯を開いただけ」
// （翻訳は別のボタンで始めた）の意味だったので読まない。読むと、その値が残る人の会議で毎回翻訳が始まる。
const TRANSLATION_PANEL_KEY = "mojiroku.liveTranslationPanel";

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* 保存できなくても今回の操作はそのまま効く */
  }
}

/** ファイル取り込み・マイク録音・後から文字起こしで話者分離をするか。既定 ON、最後の選択を覚える。 */
export const getDiarizePref = () => read(DIARIZE_KEY) !== "0";
export const setDiarizePref = (on: boolean) => write(DIARIZE_KEY, on ? "1" : "0");

/** サイドバーを細く畳んでいるか。 */
export const getSidebarCollapsed = () => read(SIDEBAR_KEY) === "1";
export const setSidebarCollapsed = (on: boolean) => write(SIDEBAR_KEY, on ? "1" : "0");

/**
 * 会議画面の翻訳パネルを開いているか（#196）。既定は閉じる（2026-12 の UI 見直しで、
 * 翻訳は「…」メニューの「翻訳を表示」で開くものにした）。
 */
export const getTranslationPanelOpen = () => read(TRANSLATION_PANEL_KEY) === "1";
export const setTranslationPanelOpen = (open: boolean) => write(TRANSLATION_PANEL_KEY, open ? "1" : "0");
