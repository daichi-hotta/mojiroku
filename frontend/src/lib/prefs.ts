// Local display preferences (#115).
const DIARIZE_KEY = "mojiroku.diarizeByDefault";
const SIDEBAR_KEY = "mojiroku.sidebarCollapsed";
// Opening the translation panel also starts translation.
const TRANSLATION_PANEL_KEY = "mojiroku.liveTranslationPanel";
const DICTATION_HINT_KEY = "mojiroku.dictationHintClosed";
const OWN_TODOS_KEY = "mojiroku.ownTodos";
const PLAYER_VOLUME_KEY = "mojiroku.playerVolume";
const PLAYER_AUDIBLE_VOLUME_KEY = "mojiroku.playerAudibleVolume";
const SKIP_QUIET_KEY = "mojiroku.playerSkipQuiet";
const PLAYER_RATE_KEY = "mojiroku.playerRate";
const PLAYER_PLACES_KEY = "mojiroku.playerPlaces";
/** Recordings whose place is remembered, the last played ones. */
const MAX_PLACES = 200;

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

/** Whether Home shows only the to-dos of the user. The name of anybody else is not kept. */
export const getOwnTodos = () => read(OWN_TODOS_KEY) === "1";
export const setOwnTodos = (only: boolean) => write(OWN_TODOS_KEY, only ? "1" : "0");

/**
 * Player volume from 0 to 1 (#470). Muting is not saved; a missing or broken value is full volume.
 */
export function getPlayerVolume(): number {
  const v = readVolume(PLAYER_VOLUME_KEY);
  return v !== null && v >= 0 ? v : 1;
}
export const setPlayerVolume = (v: number) => write(PLAYER_VOLUME_KEY, String(v));

/**
 * Last audible player volume, which the mute button brings back when the saved volume is 0.
 * A missing, broken or zero value is full volume.
 */
export function getPlayerAudibleVolume(): number {
  const v = readVolume(PLAYER_AUDIBLE_VOLUME_KEY);
  return v !== null && v > 0 ? v : 1;
}
export const setPlayerAudibleVolume = (v: number) => {
  if (v > 0 && v <= 1) write(PLAYER_AUDIBLE_VOLUME_KEY, String(v));
};

/** Playback jumps over long parts without a transcript line. Off until chosen, since speech can be missing there. */
export const getSkipQuiet = () => read(SKIP_QUIET_KEY) === "1";
export const setSkipQuietPref = (on: boolean) => write(SKIP_QUIET_KEY, on ? "1" : "0");

/** Playback speed, or null without a choice. The player knows which speeds there are. */
export const getPlayerRate = (): number | null => Number(read(PLAYER_RATE_KEY)) || null;
export const setPlayerRate = (rate: number) => write(PLAYER_RATE_KEY, String(rate));

/** Pairs of a recording and the milliseconds where its playback stopped, the last played one at the end. */
function readPlaces(): [string, number][] {
  try {
    const list: unknown = JSON.parse(read(PLAYER_PLACES_KEY) ?? "[]");
    if (!Array.isArray(list)) return [];
    return list.filter((p) => Array.isArray(p) && typeof p[0] === "string" && Number.isFinite(p[1]) && p[1] > 0);
  } catch {
    return [];
  }
}
export const getPlayerPlace = (id: string): number | null => readPlaces().find(([other]) => other === id)?.[1] ?? null;
/** Null forgets the place. */
export function setPlayerPlace(id: string, ms: number | null) {
  const others = readPlaces().filter(([other]) => other !== id);
  const places = ms === null ? others : [...others, [id, Math.round(ms)]];
  write(PLAYER_PLACES_KEY, JSON.stringify(places.slice(-MAX_PLACES)));
}

function readVolume(key: string): number | null {
  const raw = read(key);
  const v = raw === null || raw.trim() === "" ? NaN : Number(raw);
  return Number.isFinite(v) && v <= 1 ? v : null;
}
