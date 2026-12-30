// Parts of a recording without a transcript line, which playback can jump over.
import type { Segment } from "@/lib/types";

export interface QuietPart {
  from: number;
  to: number;
}

/** Shorter pauses belong to the conversation. */
export const QUIET_MS = 3000;
/** Stays audible on both sides, because the times of a line can be a little off. */
const MARGIN_MS = 500;
/** A player can land just before the place it was sent to, and must not be sent there again. */
const LANDING_MS = 100;

/** The parts before and between lines, in order. What follows the last line is not one: nothing comes after it. */
export function quietParts(segments: Pick<Segment, "start_ms" | "end_ms">[]): QuietPart[] {
  const parts: QuietPart[] = [];
  let heard = 0;
  for (const s of [...segments].sort((a, b) => a.start_ms - b.start_ms)) {
    if (s.start_ms - heard >= QUIET_MS) {
      parts.push({ from: heard === 0 ? 0 : heard + MARGIN_MS, to: s.start_ms - MARGIN_MS });
    }
    heard = Math.max(heard, s.end_ms);
  }
  return parts;
}

/** Where playback goes on when `ms` is in a quiet part, else null. */
export function afterQuiet(parts: QuietPart[], ms: number): number | null {
  return parts.find((p) => ms >= p.from && ms < p.to - LANDING_MS)?.to ?? null;
}

/**
 * Moves by `delta` without counting quiet parts. Otherwise a step back into a long one would be
 * undone at once by the jump over it, and nothing before it could be reached.
 */
export function stepOver(parts: QuietPart[], ms: number, delta: number): number {
  let at = ms;
  let left = Math.abs(delta);
  if (delta < 0) {
    for (const p of [...parts].reverse()) {
      if (p.from >= at) continue;
      const heard = Math.max(0, at - p.to);
      if (heard > left) break;
      left -= heard;
      at = p.from;
    }
    return Math.max(0, at - left);
  }
  for (const p of parts) {
    if (p.to <= at) continue;
    const heard = Math.max(0, p.from - at);
    if (heard > left) break;
    left -= heard;
    at = p.to;
  }
  return at + left;
}
