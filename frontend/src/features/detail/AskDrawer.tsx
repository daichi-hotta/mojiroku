// 録音に質問する引き出し（#37）。質問はこの Mac のモデルが答える。質問と答えは asks.ts が
// 画面の外で持つので、引き出しを閉じても録音を離れても残る。
import { useEffect, useRef, useState } from "react";
import { Drawer } from "@/components/ui";
import { editorKey } from "@/components/composite";
import { SendIcon, SparklesIcon, StopIcon, XIcon } from "@/components/icons";
import { useI18n } from "@/i18n";
import { ask, clampQuestion, clearStoppedAsk, useAskProgress, useAsks, useStoppedAsk } from "@/lib/asks";
import { shownSummaryModel } from "@/lib/summaryModel";
import { cancelAsk, getSettings, summaryModelInfo } from "@/lib/tauri";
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
  const progress = useAskProgress(recordingId);
  const stopped = useStoppedAsk(recordingId);
  const scrollRef = useRef<HTMLDivElement>(null);

  const busy = entries.some((e) => e.state === "running");

  // 質問に使うモデル（設定画面と同じ）がまだ無ければ、その大きさ。質問がダウンロードを始めることを
  // 最初の質問の前に知らせる（#423）。開くたびと質問が終わるたびに確かめ直すので、
  // ダウンロードが済めば消える。
  const [downloadSize, setDownloadSize] = useState<string | null>(null);
  useEffect(() => {
    if (!open || busy) return;
    let live = true;
    Promise.all([summaryModelInfo(), getSettings()])
      .then(([info, cfg]) => {
        const model = shownSummaryModel(info, cfg.local_summary_model);
        if (live) setDownloadSize(model && !model.downloaded ? model.size : null);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [open, busy]);

  // やめた質問を入力欄に戻す。待つ間に何か打っていればそちらを残す。
  useEffect(() => {
    if (stopped === null) return;
    setInput((cur) => (cur.trim() ? cur : stopped));
    clearStoppedAsk(recordingId);
  }, [stopped, recordingId]);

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

      <div className="shrink-0 border-b border-line px-5 py-2 text-[11px] text-muted">
        {a.note}
        {downloadSize && <div className="mt-1">{a.download(downloadSize)}</div>}
      </div>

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
          // 選択枠は中の素の入力欄ではなく、角の丸い枠の周りに出す。
          className="flex items-center gap-2.5 rounded-card border border-border-3 bg-surface-2 px-3 py-2 has-[input:focus-visible]:outline-2 has-[input:focus-visible]:outline-offset-2 has-[input:focus-visible]:outline-brand-light"
        >
          <input
            autoFocus
            value={input}
            onChange={(e) => setInput(clampQuestion(e.target.value))}
            onKeyDown={(e) => {
              const key = editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });
              // 変換を確定する Enter では送らない。
              if (e.key === "Enter" && key !== "save") e.preventDefault();
              // 変換の候補に戻る Esc で引き出し（window で Esc を聞く）を閉じない。
              if (e.key === "Escape" && key !== "cancel") e.stopPropagation();
            }}
            placeholder={a.placeholder}
            aria-label={a.placeholder}
            style={{ outline: "none" }}
            className="min-w-0 flex-1 bg-transparent text-[14px] text-ink placeholder:text-dim"
          />
          {/* 送ると止めるは key の違う別の要素にする。同じ要素だと、押している間に入れ替わって
              止めるつもりで送ったり、送るつもりで止めたりする。二度押しの二度目が入れ替わった
              ボタンに届くので、止めるも送るも二度目のクリック（detail が 2 以上）を無視する。
              Enter での送信は detail が 0 なので通る。 */}
          {busy ? (
            <button
              key="stop"
              type="button"
              onClick={(e) => {
                if (e.detail > 1) return;
                void cancelAsk(recordingId);
              }}
              aria-label={a.stop}
              title={a.stop}
              className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl border border-border-2 bg-surface text-sub transition-colors hover:bg-hover hover:text-ink"
            >
              <StopIcon size={14} />
            </button>
          ) : (
            <button
              key="send"
              type="submit"
              onClick={(e) => {
                if (e.detail > 1) e.preventDefault();
              }}
              aria-label={a.send}
              className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl bg-brand text-on-brand transition-[filter] hover:brightness-110"
            >
              <SendIcon size={14} />
            </button>
          )}
        </form>
      </div>
    </Drawer>
  );
}
