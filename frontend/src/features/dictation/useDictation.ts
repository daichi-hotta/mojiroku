// The settings of dictation and whether it works (ADR-0065), shared by the page and its drawer.
import { useCallback, useEffect, useState } from "react";
import { dictationStatus, getSettings, setSettings, type DictationStatus } from "@/lib/tauri";
import type { Settings } from "@/lib/types";

export type DictationPatch = Partial<
  Pick<
    Settings,
    "dictation_enabled" | "dictation_shortcut" | "dictation_sounds" | "dictation_history" | "dictation_line_breaks" | "dictation_paragraphs" | "dictation_history_told"
  >
>;

// Kept outside, so that the first try also waits for a user who left the page.
/** What macOS said last. */
let wasForbidden = false;
/** The user has not finished or skipped the first try. */
let firstTryWaits = false;

export function useDictation() {
  const [cfg, setCfg] = useState<Settings | null>(null);
  const [status, setStatus] = useState<DictationStatus | null>(null);
  const [error, setError] = useState<unknown>(null);
  const enabled = cfg?.dictation_enabled ?? false;

  // The user allowed mojiroku in System Settings since this page was last on the screen.
  const [justAllowed, setJustAllowed] = useState(firstTryWaits);

  const check = useCallback(
    () =>
      dictationStatus().then((next) => {
        if (wasForbidden && next.accessibility) setJustAllowed((firstTryWaits = true));
        wasForbidden = !next.accessibility;
        setStatus(next);
      }, () => {}),
    [],
  );
  useEffect(() => {
    getSettings().then(setCfg, () => {});
  }, []);
  // The permission changes in System Settings, so look again when the user comes back.
  const keys = cfg?.dictation_shortcut;
  useEffect(() => {
    if (!enabled) return;
    void check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, [enabled, keys, check]);

  // Rust refuses a shortcut it cannot register, so show a change only once it is saved.
  const save = useCallback(async (patch: DictationPatch): Promise<boolean> => {
    setError(null);
    try {
      const current = await getSettings();
      const next = { ...current, ...patch };
      // Who turns dictation on sees the switch for the history beside it and needs no notice.
      if (next.dictation_enabled && !current.dictation_enabled) next.dictation_history_told = true;
      await setSettings(next);
      setCfg(next);
      return true;
    } catch (e) {
      setError(e);
      return false;
    }
  }, []);

  const works = !!status && status.shortcut && status.accessibility && status.microphone && status.speech_model;
  return {
    cfg,
    status,
    error,
    save,
    enabled,
    /** Something is left to do before dictation works. Unknown counts as no, so nothing flashes. */
    needsSetup: cfg !== null && (!enabled || (status !== null && !works)),
    ready: enabled && works,
    /** The user has to add mojiroku to a list of macOS by hand. */
    needsAccessByHand: enabled && status !== null && !status.accessibility && status.access_by_hand,
    justAllowed,
    forgetJustAllowed: () => setJustAllowed((firstTryWaits = false)),
  };
}

export type DictationState = ReturnType<typeof useDictation>;
