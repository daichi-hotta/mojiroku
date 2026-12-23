// 録音に質問する引き出し（#37）。質問はこの Mac のモデルが答える。質問と答えは asks.ts が
// 画面の外で持つので、引き出しを閉じても録音を離れても残る。
import { useEffect, useRef, useState } from "react";
import { Drawer } from "@/components/ui";
import { SendIcon, SparklesIcon, XIcon } from "@/components/icons";
import { useI18n } from "@/i18n";
import { ask, useAsks } from "@/lib/asks";
import { useAskProgress } from "@/lib/tauri";
import type { Progress } from "@/lib/types";
import { AskThread } from "./AskThread";

export function AskDrawer({
  open,
  onClose,
  title,
  recordingId,
  onSeek,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  recordingId: string;
  /** その時刻から再生する関数。無ければその時刻は再生できない。 */
  onSeek: (ms: number) => (() => void) | undefined;
}) {
  const { t } = useI18n();
  const a = t.detail.ask;
  const entries = useAsks(recordingId);
  const [input, setInput] = useState("");
  const [progress, setProgress] = useState<Progress | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  const runningId = entries.find((e) => e.state === "running")?.id ?? null;
  const busy = runningId !== null;

  // 前の質問の進捗を新しい質問に出さない。
  useEffect(() => setProgress(null), [runningId]);

  useAskProgress((p) => {
    if (p.recording_id === recordingId) setProgress(p);
  });

  // 新しい質問や答えで最下部へスクロール。
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTo({ top: el.scrollHeight });
  }, [entries, open]);

  const send = (raw: string) => {
    if (busy || !raw.trim()) return;
    void ask(recordingId, raw);
    setInput("");
  };

  return (
    <Drawer open={open} onClose={onClose} width={468}>
      {/* ヘッダ */}
      <div className="flex shrink-0 items-center justify-between border-b border-line px-5 py-3.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl bg-brand text-on-brand">
            <SparklesIcon size={15} />
          </span>
          <div className="min-w-0">
            <div className="text-[14px] font-bold text-ink">{a.title}</div>
            <div className="truncate text-[11px] text-faint">{title}</div>
          </div>
        </div>
        <button
          onClick={onClose}
          aria-label={t.common.close}
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-btn text-sub transition-colors hover:bg-hover hover:text-ink"
        >
          <XIcon size={16} />
        </button>
      </div>

      <div className="shrink-0 border-b border-line px-5 py-2 text-[11px] text-muted">{a.note}</div>

      {/* 質問と答え */}
      <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <AskThread entries={entries} progress={progress} onSeek={onSeek} />
      </div>

      {/* 入力 */}
      <div className="shrink-0 border-t border-line px-5 pb-4 pt-3">
        <div className="mb-2.5 flex flex-wrap gap-1.5">
          {a.suggestions.map((s) => (
            <button
              key={s}
              type="button"
              disabled={busy}
              onClick={() => send(s)}
              className="rounded-full border border-border-2 bg-surface-2 px-3 py-1.5 text-[12px] text-body transition-colors hover:bg-hover disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-surface-2"
            >
              {s}
            </button>
          ))}
        </div>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            send(input);
          }}
          className="flex items-center gap-2.5 rounded-card border border-border-3 bg-surface-2 px-3 py-2"
        >
          <input
            value={input}
            onChange={(e) => setInput(e.target.value)}
            placeholder={a.placeholder}
            aria-label={a.placeholder}
            className="min-w-0 flex-1 bg-transparent text-[14px] text-ink outline-none placeholder:text-dim"
          />
          <button
            type="submit"
            aria-label={a.send}
            disabled={busy}
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl bg-brand text-on-brand transition-[filter] hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:brightness-100"
          >
            <SendIcon size={14} />
          </button>
        </form>
      </div>
    </Drawer>
  );
}
