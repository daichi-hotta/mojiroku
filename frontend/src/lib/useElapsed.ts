// 録音の経過秒（1 秒ごとに更新）。サイドバーの「記録中の会議」とホームのカードが使う。
import { useEffect, useState } from "react";
import { elapsedSeconds } from "@/lib/types";

/** stoppedAt を渡すと、その時刻で止まる（停止の確定を待つ間に数え続けないため）。 */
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
