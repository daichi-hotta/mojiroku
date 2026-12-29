import { beforeEach, describe, expect, it } from "vitest";
import {
  closeDictationHint,
  getDiarizePref,
  getDictationHintClosed,
  getPlayerAudibleVolume,
  getPlayerPlace,
  getPlayerRate,
  getPlayerVolume,
  getTranslationPanelOpen,
  setDiarizePref,
  setPlayerAudibleVolume,
  setPlayerPlace,
  setPlayerRate,
  setPlayerVolume,
  setTranslationPanelOpen,
} from "./prefs";

describe("diarize preference (#115)", () => {
  beforeEach(() => {
    const store = new Map<string, string>();
    (globalThis as { localStorage?: unknown }).localStorage = {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => void store.set(k, v),
    };
  });
  it("is on by default and remembers the last choice", () => {
    expect(getDiarizePref()).toBe(true);
    setDiarizePref(false);
    expect(getDiarizePref()).toBe(false);
    setDiarizePref(true);
    expect(getDiarizePref()).toBe(true);
  });
  it("keeps the translation panel closed by default and remembers opening it (#196)", () => {
    expect(getTranslationPanelOpen()).toBe(false);
    setTranslationPanelOpen(true);
    expect(getTranslationPanelOpen()).toBe(true);
    setTranslationPanelOpen(false);
    expect(getTranslationPanelOpen()).toBe(false);
  });
  it("shows the dictation hint until it is closed, then keeps it closed (#492)", () => {
    expect(getDictationHintClosed()).toBe(false);
    closeDictationHint();
    expect(getDictationHintClosed()).toBe(true);
  });
  it("ignores the panel state saved by the old toggle, which did not start translation", () => {
    localStorage.setItem("mojiroku.translationPanelOpen", "1");
    expect(getTranslationPanelOpen()).toBe(false);
  });
  it("keeps the player volume and reads a missing or broken value as full volume (#470)", () => {
    expect(getPlayerVolume()).toBe(1);
    setPlayerVolume(0.35);
    expect(getPlayerVolume()).toBe(0.35);
    setPlayerVolume(0);
    expect(getPlayerVolume()).toBe(0);
    for (const broken of ["", " ", "abc", "-0.1", "1.5", "NaN", "Infinity"]) {
      localStorage.setItem("mojiroku.playerVolume", broken);
      expect(getPlayerVolume(), broken).toBe(1);
    }
  });
  it("keeps the playback speed", () => {
    expect(getPlayerRate()).toBeNull();
    setPlayerRate(1.5);
    expect(getPlayerRate()).toBe(1.5);
    localStorage.setItem("mojiroku.playerRate", "fast");
    expect(getPlayerRate()).toBeNull();
  });
  it("keeps the places of the recordings played last", () => {
    expect(getPlayerPlace("a")).toBeNull();
    setPlayerPlace("a", 61_000.4);
    setPlayerPlace("b", 5_000);
    expect(getPlayerPlace("a")).toBe(61_000);
    setPlayerPlace("b", null);
    expect(getPlayerPlace("b")).toBeNull();
    for (let i = 0; i < 199; i++) setPlayerPlace(`r${i}`, 1);
    expect(getPlayerPlace("a")).toBe(61_000);
    setPlayerPlace("one more", 1);
    expect(getPlayerPlace("a")).toBeNull();
    for (const broken of ["{", "null", '[["a"],["a","x"],["a",-1],7]']) {
      localStorage.setItem("mojiroku.playerPlaces", broken);
      expect(getPlayerPlace("a"), broken).toBeNull();
    }
  });
  it("keeps the last audible player volume and never reads it as 0 (#470)", () => {
    expect(getPlayerAudibleVolume()).toBe(1);
    setPlayerAudibleVolume(0.2);
    expect(getPlayerAudibleVolume()).toBe(0.2);
    setPlayerAudibleVolume(0);
    expect(getPlayerAudibleVolume()).toBe(0.2);
    for (const broken of ["", "0", "abc", "-0.1", "1.5", "NaN"]) {
      localStorage.setItem("mojiroku.playerAudibleVolume", broken);
      expect(getPlayerAudibleVolume(), broken).toBe(1);
    }
  });
  it("falls back to on when storage is unavailable", () => {
    (globalThis as { localStorage?: unknown }).localStorage = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("blocked");
      },
    };
    expect(getDiarizePref()).toBe(true);
    expect(() => setDiarizePref(false)).not.toThrow();
  });
});
