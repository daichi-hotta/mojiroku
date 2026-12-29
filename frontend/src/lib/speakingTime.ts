// How long each speaker of a transcript spoke.
import { SPEAKER_PALETTE, speakerIndex, type Segment } from "@/lib/types";

export interface SpeakingTime {
  speakerId: string;
  ms: number;
  /** Of the time of all speakers, in whole percent. All together are 100. */
  percent: number;
}

/**
 * The longest first. Lines of one speaker that overlap count once; two speakers at the same time count for both.
 * Lines without a speaker are left out.
 */
export function speakingTimes(segments: Pick<Segment, "start_ms" | "end_ms" | "speaker_id">[]): SpeakingTime[] {
  const heard = new Map<string, { ms: number; until: number }>();
  for (const s of [...segments].sort((a, b) => a.start_ms - b.start_ms)) {
    if (!s.speaker_id) continue;
    const one = heard.get(s.speaker_id) ?? { ms: 0, until: 0 };
    one.ms += Math.max(0, s.end_ms - Math.max(s.start_ms, one.until));
    one.until = Math.max(one.until, s.end_ms);
    heard.set(s.speaker_id, one);
  }
  const all = [...heard].filter(([, one]) => one.ms > 0).sort((a, b) => b[1].ms - a[1].ms);
  const total = all.reduce((sum, [, one]) => sum + one.ms, 0);
  const times = all.map(([speakerId, { ms }]) => ({ speakerId, ms, percent: Math.floor((ms / total) * 100) }));
  // What rounding down leaves goes to those who lost the most by it.
  const lost = (t: SpeakingTime) => (t.ms / total) * 100 - t.percent;
  const left = 100 - times.reduce((sum, t) => sum + t.percent, 0);
  for (const t of [...times].sort((a, b) => lost(b) - lost(a)).slice(0, left)) t.percent++;
  return times;
}

/**
 * A place in the palette for each speaker, all different while there are enough. Detected speakers keep the colour
 * they have elsewhere, and of the others, such as the user, one that would share a colour takes the next free one.
 */
export function distinctColors(speakerIds: string[]): Map<string, number> {
  const detected = (id: string) => /^S\d+$/.test(id);
  const colors = new Map<string, number>();
  const taken = new Set<number>();
  for (const id of [...speakerIds].sort((a, b) => Number(detected(b)) - Number(detected(a)))) {
    let color = speakerIndex(id);
    for (let i = 0; taken.has(color) && i < SPEAKER_PALETTE.length; i++) color = (color + 1) % SPEAKER_PALETTE.length;
    taken.add(color);
    colors.set(id, color);
  }
  return colors;
}
