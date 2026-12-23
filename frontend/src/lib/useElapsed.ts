// Refresh elapsed seconds across screens.
import { useEffect, useState } from "react";
import { elapsedSeconds } from "@/lib/types";

/** Freeze at stoppedAt while waiting for confirmation. */
export function useElapsed(startedAt: number | null, stoppedAt: number | null = null): number {
  const [elapsed, setElapsed] = useState(() => elapsedSeconds(startedAt, stoppedAt ?? Date.now()));
  useEffect(() => {
    setElapsed(elapsedSeconds(startedAt, stoppedAt ?? Date.now()));
    if (startedAt == null || stoppedAt != null) return;
    const id = window.setInterval(() => setElapsed(elapsedSeconds(startedAt, Date.now())), 1000);
    return () => clearInterval(id);
  }, [startedAt, stoppedAt]);
  return elapsed;
}
