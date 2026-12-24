// Local display preferences (#115).
const DIARIZE_KEY = "mojiroku.diarizeByDefault";
const SIDEBAR_KEY = "mojiroku.sidebarCollapsed";
// Opening the translation panel also starts translation.
const TRANSLATION_PANEL_KEY = "mojiroku.liveTranslationPanel";
const DICTATION_HINT_KEY = "mojiroku.dictationHintClosed";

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
    /* Keep this session's change even if persistence fails. */
  }
}

/** Speaker preference for file imports, mic recordings and later transcription. */
export const getDiarizePref = () => read(DIARIZE_KEY) !== "0";
export const setDiarizePref = (on: boolean) => write(DIARIZE_KEY, on ? "1" : "0");

/** Collapsed sidebar preference. */
export const getSidebarCollapsed = () => read(SIDEBAR_KEY) === "1";
export const setSidebarCollapsed = (on: boolean) => write(SIDEBAR_KEY, on ? "1" : "0");

/**
 * Meeting translation panel visibility (#196).
 */
export const getTranslationPanelOpen = () => read(TRANSLATION_PANEL_KEY) === "1";
export const setTranslationPanelOpen = (open: boolean) => write(TRANSLATION_PANEL_KEY, open ? "1" : "0");

/** The hint on Home that leads to dictation, once closed, stays closed (#492). */
export const getDictationHintClosed = () => read(DICTATION_HINT_KEY) === "1";
export const closeDictationHint = () => write(DICTATION_HINT_KEY, "1");
