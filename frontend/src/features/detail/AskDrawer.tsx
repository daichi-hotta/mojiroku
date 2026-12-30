// Ask about this recording (#37), or about the minutes of several (ADR-0096), using the local model.
import { useEffect, useRef, useState } from "react";
import { DialogTitle, Drawer } from "@/components/ui";
import { editorKey } from "@/components/composite";
import { SendIcon, SparklesIcon, StopIcon, XIcon } from "@/components/icons";
import { useI18n } from "@/i18n";
import { ask, askAbout, clampQuestion, clearStoppedAsk, meetingsKey, useAskProgress, useAsks, useStoppedAsk, type AskedSet } from "@/lib/asks";
import { shownSummaryModel } from "@/lib/summaryModel";
import { cancelAsk, getSettings, summaryModelInfo } from "@/lib/tauri";
import { useUnsavedText } from "@/lib/unsavedText";
import { AskThread } from "./AskThread";

export type AskAbout =
  | {
      recordingId: string;
      /** Optional timestamp seek callback. */
      onSeek: (ms: number) => (() => void) | undefined;
    }
  | AskedSet & {
      /** Undefined for a recording that is gone. */
      onOpen: (recordingId: string) => (() => void) | undefined;
    };

export function AskDrawer({
  open,
  onClose,
  title,
  about,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  about: AskAbout;
}) {
  const { t } = useI18n();
  const a = "meetings" in about ? { ...t.detail.ask, ...t.history.ask } : t.detail.ask;
  const recordingId = "meetings" in about ? meetingsKey(about.meetings) : about.recordingId;
  const entries = useAsks(recordingId);
  const [input, setInput] = useState("");
  // Also while the drawer is closed: the question is there again when it opens.
  useUnsavedText(input.trim() !== "");
  const progress = useAskProgress(recordingId);
  const stopped = useStoppedAsk(recordingId);
  const scrollRef = useRef<HTMLDivElement>(null);

  const busy = entries.some((e) => e.state === "running");

  // Download size if the configured model is missing.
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

  // Restore canceled input unless the user has typed something else.
  useEffect(() => {
    if (stopped === null) return;
    setInput((cur) => (cur.trim() ? cur : stopped));
    clearStoppedAsk(recordingId);
  }, [stopped, recordingId]);

  // Scroll to new questions and answers.
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTo({ top: el.scrollHeight });
  }, [entries, open]);

  const send = (raw: string) => {
    if (busy || !raw.trim()) return;
    void ("meetings" in about ? askAbout({ meetings: about.meetings, without: about.without }, raw) : ask(recordingId, raw));
    setInput("");
  };

  return (
    <Drawer open={open} onClose={onClose} width={468}>
      {/* Header */}
      <div className="flex shrink-0 items-center justify-between border-b border-line px-5 py-3.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl bg-brand text-on-brand">
            <SparklesIcon size={15} />
          </span>
          <div className="min-w-0">
            <DialogTitle>{a.title}</DialogTitle>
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

      {/* Questions and answers */}
      <div ref={scrollRef} className="relative min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <AskThread entries={entries} progress={progress} about={about} />
      </div>

      {/* Input */}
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
          // Put the focus ring on the rounded wrapper.
          className="flex items-center gap-2.5 rounded-card border border-border-3 bg-surface-2 px-3 py-2 has-[input:focus-visible]:outline-2 has-[input:focus-visible]:outline-offset-2 has-[input:focus-visible]:outline-brand-light"
        >
          <input
            autoFocus
            value={input}
            onChange={(e) => setInput(clampQuestion(e.target.value))}
            onKeyDown={(e) => {
              const key = editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });
              // Ignore Enter during IME composition.
              if (e.key === "Enter" && key !== "save") e.preventDefault();
              // Keep IME Escape away from the drawer's window handler.
              if (e.key === "Escape" && key !== "cancel") e.stopPropagation();
            }}
            placeholder={a.placeholder}
            aria-label={a.placeholder}
            style={{ outline: "none" }}
            className="min-w-0 flex-1 bg-transparent text-[14px] text-ink placeholder:text-dim"
          />
          {/* Key Send and Stop separately to avoid changing actions mid-click.
              A second click may reach the replacement button.
              Ignore clicks with detail >= 2 for both actions.
              Enter still works because its detail is zero. */}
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
