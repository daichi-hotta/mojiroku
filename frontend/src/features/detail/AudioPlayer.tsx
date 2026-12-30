// The parent follows playback via onTime and controls seeking.
import { useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from "react";
import { useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import {
  getPlayerAudibleVolume,
  getPlayerPlace,
  getPlayerRate,
  getPlayerVolume,
  getSkipQuiet,
  setPlayerAudibleVolume,
  setPlayerPlace,
  setPlayerRate,
  setPlayerVolume,
  setSkipQuietPref,
} from "@/lib/prefs";
import { afterQuiet, quietParts, stepOver } from "@/lib/quietParts";
import { formatDuration, type Segment } from "@/lib/types";
import {
  PauseIcon,
  PlayIcon,
  SkipBackIcon,
  SkipForwardIcon,
  SkipQuietIcon,
  SpeakerIcon,
  SpeakerMutedIcon,
} from "@/components/icons";

/** Detail view playback controls (#110). */
export interface AudioPlayerHandle {
  /** Seek in milliseconds and optionally play. */
  seek: (ms: number, play?: boolean) => void;
  toggle: () => void;
  isPlaying: () => boolean;
  /** Seek by signed milliseconds (#111). */
  skip: (deltaMs: number) => void;
}

/** Cycle through playback speeds (#111). */
export const PLAYBACK_RATES = [1, 1.25, 1.5, 2] as const;
export function nextRate(rate: number): number {
  const i = PLAYBACK_RATES.indexOf(rate as (typeof PLAYBACK_RATES)[number]);
  return PLAYBACK_RATES[(i + 1) % PLAYBACK_RATES.length];
}

/** The speed of the last recording. */
function savedRate(): number {
  const rate = getPlayerRate();
  return PLAYBACK_RATES.find((r) => r === rate) ?? 1;
}

/** A place this near to the start or the end is not worth coming back to. */
const PLACE_MARGIN_MS = 10_000;
/** While playing, the place is saved this often, so that it survives the end of the app. */
const PLACE_EVERY_MS = 5_000;

const NO_LINES: Segment[] = [];

export function AudioPlayer({
  src,
  recordingId,
  segments = NO_LINES,
  fallbackDurationMs,
  onTime,
  onPlayingChange,
  blocked = false,
  ref,
}: {
  src: string;
  /** Playback goes on where it stopped in this recording. */
  recordingId?: string;
  /** Lines of the transcript; long parts without one can be skipped. */
  segments?: Segment[];
  fallbackDurationMs: number;
  /** A running recording would take in what is played. */
  blocked?: boolean;
  /** Report position in milliseconds to highlight the current line. */
  onTime?: (ms: number) => void;
  onPlayingChange?: (playing: boolean) => void;
  ref?: Ref<AudioPlayerHandle>;
}) {
  return (
    <SourceAudioPlayer
      key={src}
      src={src}
      recordingId={recordingId}
      segments={segments}
      fallbackDurationMs={fallbackDurationMs}
      onTime={onTime}
      onPlayingChange={onPlayingChange}
      blocked={blocked}
      handleRef={ref}
    />
  );
}

function SourceAudioPlayer({
  src,
  recordingId,
  segments,
  fallbackDurationMs,
  onTime,
  onPlayingChange,
  blocked,
  handleRef,
}: {
  src: string;
  recordingId?: string;
  segments: Segment[];
  fallbackDurationMs: number;
  blocked: boolean;
  onTime?: (ms: number) => void;
  onPlayingChange?: (playing: boolean) => void;
  handleRef?: Ref<AudioPlayerHandle>;
}) {
  const { t } = useI18n();
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [playing, setPlayingState] = useState(false);
  const [currentMs, setCurrentMsState] = useState(0);
  const [mediaDurationMs, setMediaDurationMs] = useState<number | null>(null);
  const [rate, setRate] = useState<number>(savedRate);
  // The volume carries over to other recordings and restarts; muting does not (#470).
  const [volume, setVolumeState] = useState(getPlayerVolume);
  const [muted, setMuted] = useState(false);
  const [skipQuiet, setSkipQuiet] = useState(getSkipQuiet);
  const quiet = useMemo(() => quietParts(segments), [segments]);
  // The button brings back the last audible volume after the slider reached 0, also after a remount.
  const lastAudible = useRef(volume > 0 ? volume : getPlayerAudibleVolume());
  const fallback = Number.isFinite(fallbackDurationMs) && fallbackDurationMs > 0 ? fallbackDurationMs : 0;
  const durationMs = mediaDurationMs ?? fallback;

  const setPlaying = (v: boolean) => {
    setPlayingState(v);
    onPlayingChange?.(v);
  };
  // Until the user plays or seeks, the page is not told of a position, and none is saved.
  const played = useRef(false);
  const sought = useRef(false);
  // Before that the player stands at 0, whatever the saved place is.
  const loaded = useRef(false);
  const place = useRef<{ ms: number; durationMs: number } | null>(null);
  const savedAt = useRef(0);
  const savePlace = () => {
    if (!recordingId || !place.current || !loaded.current) return;
    const { ms, durationMs } = place.current;
    savedAt.current = ms;
    setPlayerPlace(recordingId, ms >= PLACE_MARGIN_MS && ms <= durationMs - PLACE_MARGIN_MS ? ms : null);
  };
  const saveLast = useRef(savePlace);
  saveLast.current = savePlace;
  useEffect(() => () => saveLast.current(), []);

  const setCurrentMs = (ms: number) => {
    setCurrentMsState(ms);
    if (!played.current && !sought.current) return;
    onTime?.(ms);
    place.current = { ms, durationMs };
    if (Math.abs(ms - savedAt.current) >= PLACE_EVERY_MS) savePlace();
  };
  const goToSavedPlace = (a: HTMLAudioElement) => {
    loaded.current = true;
    const ms = recordingId ? getPlayerPlace(recordingId) : null;
    // A click on a line was faster, or the file is another one.
    if (ms === null || sought.current || !(ms < a.duration * 1000)) return;
    a.currentTime = ms / 1000;
    savedAt.current = ms;
    setCurrentMs(ms);
  };

  const readDuration = (audio: HTMLAudioElement) => {
    const duration = audio.duration;
    setMediaDurationMs(Number.isFinite(duration) && duration > 0 ? duration * 1000 : null);
  };

  const resetMedia = () => {
    loaded.current = false;
    setMediaDurationMs(null);
    setPlaying(false);
    setCurrentMsState(0);
    onTime?.(0);
  };

  const start = (a: HTMLAudioElement) => {
    if (!blocked) a.play().catch(() => setPlaying(false));
  };
  useEffect(() => {
    if (blocked) audioRef.current?.pause();
  }, [blocked]);

  const toggle = () => {
    const a = audioRef.current;
    if (!a) return;
    if (a.paused) start(a);
    else a.pause();
  };

  const seekTo = (ms: number, play = false) => {
    const a = audioRef.current;
    if (!a) return;
    const clamped = Math.max(0, durationMs > 0 ? Math.min(ms, durationMs) : ms);
    sought.current = true;
    a.currentTime = clamped / 1000;
    setCurrentMs(clamped);
    if (play && a.paused) start(a);
  };

  const skip = (deltaMs: number) => {
    const a = audioRef.current;
    if (!a) return;
    // Before the audio is loaded the player does not stand at the saved place yet.
    const waiting = !loaded.current && !sought.current && recordingId ? getPlayerPlace(recordingId) : null;
    seekTo(stepOver(skipQuiet ? quiet : [], waiting ?? a.currentTime * 1000, deltaMs));
  };

  const followPlayback = (a: HTMLAudioElement) => {
    const ms = a.currentTime * 1000;
    const next = skipQuiet && !a.paused && !a.seeking ? afterQuiet(quiet, ms) : null;
    if (next === null) setCurrentMs(ms);
    else seekTo(next);
  };

  const toggleSkipQuiet = () => {
    setSkipQuiet(!skipQuiet);
    setSkipQuietPref(!skipQuiet);
  };

  const cycleRate = () => {
    const next = nextRate(rate);
    setRate(next);
    setPlayerRate(next);
    if (audioRef.current) audioRef.current.playbackRate = next;
  };

  useEffect(() => {
    const a = audioRef.current;
    if (!a) return;
    a.volume = volume;
    a.muted = muted;
  }, [volume, muted]);

  // Steps on the way down to 0 are not saved, so the button does not bring back 5%.
  const setLastAudible = (v: number) => {
    lastAudible.current = v;
    setPlayerAudibleVolume(v);
  };
  const rememberAudible = () => {
    if (volume > 0) setLastAudible(volume);
  };
  const changeVolume = (v: number) => {
    setVolumeState(v);
    setMuted(false);
    setPlayerVolume(v);
    if (v > volume) setLastAudible(v);
  };

  const silent = muted || volume === 0;
  const toggleMute = () => {
    if (volume === 0) changeVolume(lastAudible.current);
    else setMuted((m) => !m);
  };

  useImperativeHandle(handleRef, () => ({
    seek: seekTo,
    toggle,
    isPlaying: () => !!audioRef.current && !audioRef.current.paused,
    skip,
  }));

  const seekFromClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (durationMs <= 0) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    seekTo(ratio * durationMs);
  };

  const pct = durationMs > 0 ? Math.min(100, (currentMs / durationMs) * 100) : 0;

  return (
    <div className="flex items-center gap-1.5">
      <audio
        ref={audioRef}
        src={src}
        preload="metadata"
        onLoadedMetadata={(e) => {
          readDuration(e.currentTarget);
          e.currentTarget.playbackRate = rate;
          goToSavedPlace(e.currentTarget);
        }}
        onDurationChange={(e) => readDuration(e.currentTarget)}
        onEmptied={resetMedia}
        onError={resetMedia}
        onTimeUpdate={(e) => followPlayback(e.currentTarget)}
        onPlay={(e) => {
          played.current = true;
          // Before the page follows the playback, or it would start at the beginning.
          setCurrentMs(e.currentTarget.currentTime * 1000);
          setPlaying(true);
        }}
        onPause={(e) => {
          setPlaying(false);
          // The last report of the position can be a moment old.
          setCurrentMs(e.currentTarget.currentTime * 1000);
          savePlace();
        }}
        onEnded={(e) => {
          // Reset actual playback as well as the display before replay or seeking.
          e.currentTarget.currentTime = 0;
          setPlaying(false);
          setCurrentMs(0);
        }}
      />
      <button
        onClick={() => skip(-15000)}
        aria-label={t.detail.page.back15}
        title={`${t.detail.page.back15}（←）`}
        className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-sub transition-colors hover:bg-hover hover:text-ink"
      >
        <SkipBackIcon size={20} />
      </button>
      <button
        onClick={toggle}
        disabled={blocked}
        aria-label={playing ? t.detail.audio.pause : t.detail.audio.play}
        title={blocked ? t.detail.audio.blocked : t.detail.audio.spaceHint}
        className="disabled:opacity-40 flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-brand text-on-brand transition-[filter] hover:brightness-110"
      >
        {playing ? <PauseIcon size={15} /> : <PlayIcon size={15} />}
      </button>
      <button
        onClick={() => skip(15000)}
        aria-label={t.detail.audio.forward15}
        title={`${t.detail.audio.forward15}（→）`}
        className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-sub transition-colors hover:bg-hover hover:text-ink"
      >
        <SkipForwardIcon size={20} />
      </button>
      <span className="ml-2 w-12 shrink-0 font-mono text-[12px] text-sub tnum">{formatDuration(currentMs)}</span>
      <div
        onClick={seekFromClick}
        onKeyDown={(e) => {
          if (e.key === "ArrowLeft") skip(-15000);
          else if (e.key === "ArrowRight") skip(15000);
          else return;
          e.preventDefault();
          e.stopPropagation();
        }}
        tabIndex={0}
        role="slider"
        aria-label={t.detail.audio.seek}
        aria-valuenow={Math.round(pct)}
        aria-valuemin={0}
        aria-valuemax={100}
        className="group relative h-1 flex-1 cursor-pointer rounded-full bg-border-3"
      >
        <div
          className="absolute inset-y-0 left-0 rounded-full bg-brand"
          style={{ width: `${pct}%` }}
        />
        <div
          className="absolute top-1/2 h-3.5 w-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white shadow-pop"
          style={{ left: `${pct}%` }}
        />
      </div>
      <span className="ml-2 shrink-0 font-mono text-[12px] text-muted tnum">{formatDuration(durationMs)}</span>
      <button
        onClick={cycleRate}
        aria-label={t.detail.audio.rate(rate)}
        title={t.detail.audio.rate(rate)}
        className="ml-1 h-7 w-11 shrink-0 rounded-full border border-border-2 font-mono text-[12px] text-sub transition-colors hover:bg-hover hover:text-ink"
      >
        {rate}x
      </button>
      {quiet.length > 0 && (
        <button
          onClick={toggleSkipQuiet}
          aria-label={t.detail.audio.skipQuiet}
          aria-pressed={skipQuiet}
          title={`${t.detail.audio.skipQuiet}: ${t.detail.audio.skipQuietHint}`}
          className={cx(
            "ml-1 flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition-colors hover:bg-hover",
            skipQuiet ? "bg-brand/16 text-brand-lighter" : "text-sub hover:text-ink",
          )}
        >
          <SkipQuietIcon size={16} />
        </button>
      )}
      <button
        onClick={toggleMute}
        aria-label={t.detail.audio.mute}
        aria-pressed={silent}
        title={t.detail.audio.mute}
        className="ml-1 flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-sub transition-colors hover:bg-hover hover:text-ink"
      >
        {silent ? <SpeakerMutedIcon size={16} /> : <SpeakerIcon size={16} />}
      </button>
      {/* A focused range input keeps the arrow keys: DetailView skips them inside inputs.
          It shows the real volume while muted so keys move from there; the icon shows the muting. */}
      <input
        type="range"
        min={0}
        max={100}
        step={5}
        value={Math.round(volume * 100)}
        onFocus={rememberAudible}
        onPointerDown={rememberAudible}
        onChange={(e) => changeVolume(Number(e.currentTarget.value) / 100)}
        aria-label={t.detail.audio.volume}
        aria-valuetext={`${Math.round(volume * 100)}%`}
        title={t.detail.audio.volume}
        className="h-1 w-16 shrink-0 cursor-pointer accent-brand"
      />
    </div>
  );
}
