// 録音の経過秒（1 秒ごとに更新）。サイドバーの「記録中の会議」とホームのカードが使う。
import { useEffect, useState } from "react";
import { elapsedSeconds } from "@/lib/types";

export function useElapsed(startedAt: number | null): number {
  const [elapsed, setElapsed] = useState(() => elapsedSeconds(startedAt, Date.now()));
  useEffect(() => {
    setElapsed(elapsedSeconds(startedAt, Date.now()));
    if (startedAt == null) return;
    const id = window.setInterval(() => setElapsed(elapsedSeconds(startedAt, Date.now())), 1000);
    return () => clearInterval(id);
  }, [startedAt]);
  return elapsed;
}
