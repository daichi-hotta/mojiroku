// Plays the audio of one dictation at a time.
import { useCallback, useEffect, useRef, useState } from "react";
import { getPlayerVolume } from "@/lib/prefs";
import { dictationAudioSrc } from "@/lib/tauri";

export function usePlayback(onError: (e: unknown) => void) {
  const [playing, setPlaying] = useState<string | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);

  const stop = useCallback(() => {
    audio.current?.pause();
    audio.current = null;
    setPlaying(null);
  }, []);
  useEffect(() => stop, [stop]);

  const toggle = async (id: string) => {
    const wasPlaying = playing === id;
    stop();
    if (wasPlaying) return;
    const player = new Audio();
    // A press on another row, or leaving the page, puts another player here or none.
    audio.current = player;
    setPlaying(id);
    player.volume = getPlayerVolume();
    const ended = () => audio.current === player && stop();
    player.onended = ended;
    try {
      const src = await dictationAudioSrc(id);
      if (!src) throw "error.dictation.audio_gone";
      if (audio.current !== player) return;
      player.src = src;
      await player.play();
    } catch (e) {
      if (audio.current !== player) return;
      stop();
      onError(e);
    }
  };
  return { playing, toggle, stop };
}
