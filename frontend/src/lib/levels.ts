// Read backend recording levels (#113).
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface RecordingLevels {
  mic: number | null;
  system: number | null;
  /** An output device did not open, so the sound of the computer is missing (Windows). */
  system_lost: boolean;
}

export const recordingLevels = () => invoke<RecordingLevels>("recording_levels");

/** Amplitude threshold for silence. */
export const SILENCE_PEAK = 0.005;
/** Seconds of silence before warning. */
export const SILENCE_WARN_SEC = 5;
const POLL_MS = 100;

/** Map peak amplitude to a 0–1 meter. */
export function peakToMeter(peak: number): number {
  if (!(peak > 0)) return 0;
  const db = 20 * Math.log10(Math.min(1, peak));
  return Math.max(0, Math.min(1, (db + 60) / 60));
}

/** Rise immediately and decay smoothly. */
export function smoothMeter(prev: number, next: number): number {
  return next >= prev ? next : Math.max(next, prev - 0.06);
}

export interface TrackLevel {
  /** Normalized meter length. */
  meter: number;
  /** Consecutive seconds of silence. */
  silentSec: number;
}

interface Levels {
  mic: TrackLevel | null;
  system: TrackLevel | null;
  systemLost: boolean;
}
const NO_LEVELS: Levels = { mic: null, system: null, systemLost: false };

/**
 * Poll only during capture. Inactive tracks have no level.
 */
export function useRecordingLevels(active: boolean): Levels {
  const [state, setState] = useState(NO_LEVELS);
  useEffect(() => {
    if (!active) {
      setState(NO_LEVELS);
      return;
    }
    let alive = true;
    const step = (prev: TrackLevel | null, peak: number | null): TrackLevel | null => {
      if (peak == null) return null;
      const meter = smoothMeter(prev?.meter ?? 0, peakToMeter(peak));
      const silentSec = peak < SILENCE_PEAK ? (prev?.silentSec ?? 0) + POLL_MS / 1000 : 0;
      return { meter, silentSec };
    };
    const h = window.setInterval(() => {
      recordingLevels()
        .then((l) => {
          if (alive)
            setState((s) => ({
              mic: step(s.mic, l.mic),
              system: step(s.system, l.system),
              systemLost: l.system_lost,
            }));
        })
        .catch(() => {});
    }, POLL_MS);
    return () => {
      alive = false;
      window.clearInterval(h);
    };
  }, [active]);
  return state;
}
