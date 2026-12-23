// 録音への質問と答えの一覧（#37）。答えの下に根拠の発言を並べ、押すとその時刻から再生する。
// AskDrawer.tsx の引き出しの中に出す。
import type { AskEntry } from "@/lib/asks";
import { formatTimestamp, type AskAnswer, type AskSource, type Progress } from "@/lib/types";
import { translateError, useI18n } from "@/i18n";
import { Spinner } from "@/components/ui";

export function AskThread({
  entries,
  progress,
  onSeek,
}: {
  /** 古い順。 */
  entries: readonly AskEntry[];
  /** 動いている質問の最後の ask://progress。無ければ null。 */
  progress: Progress | null;
  /** その時刻から再生する関数。無ければその時刻は再生できない。 */
  onSeek: (ms: number) => (() => void) | undefined;
}) {
  return (
    <div aria-live="polite" className="flex flex-col gap-4">
      {entries.map((e) => (
        <div key={e.id} className="flex flex-col gap-2">
          <div className="max-w-[78%] self-end whitespace-pre-wrap rounded-card rounded-br-tag bg-brand px-3.5 py-2.5 text-[14px] leading-relaxed text-on-brand">
            {e.question}
          </div>
          <div className="max-w-[86%] self-start rounded-card rounded-tl-tag border border-border-2 bg-surface-2 px-4 py-3 text-[14px] leading-relaxed text-speech">
            {e.state === "running" ? (
              <Running progress={progress} />
            ) : e.state === "answered" ? (
              <Answer answer={e.answer} onSeek={onSeek} />
            ) : (
              <Failed error={e.error} />
            )}
          </div>
        </div>
      ))}
    </div>
  );
}

function Running({ progress }: { progress: Progress | null }) {
  const { t } = useI18n();
  const tm = t.detail.templateModal;
  // 大きさの分からない DL は % を出さない（DetailView の genLabel と同じ）。
  const label =
    progress?.stage === "queued"
      ? tm.progressQueued
      : progress?.stage === "download_llm" && progress.total
        ? tm.progressDownload(Math.min(100, Math.round((progress.done / progress.total) * 100)))
        : t.detail.ask.working;
  // 段階や DL の % はリストの aria-live に入るので、変わるたびに読み上げられないよう隠し、
  // 読み上げには段階によらず同じ文言を渡す。
  return (
    <div className="flex items-center gap-2 text-[13px] text-muted">
      <Spinner size={13} />
      <span aria-hidden="true">{label}</span>
      <span className="sr-only">{t.detail.ask.working}</span>
    </div>
  );
}

function Failed({ error }: { error: string }) {
  const { t } = useI18n();
  return <p className="whitespace-pre-wrap text-[13px] text-danger">{translateError(error, t)}</p>;
}

function Answer({ answer, onSeek }: { answer: AskAnswer; onSeek: (ms: number) => (() => void) | undefined }) {
  const { t } = useI18n();
  const a = t.detail.ask;
  return (
    <>
      <p className="whitespace-pre-wrap">{answer.text}</p>
      {answer.sources.length > 0 && (
        <div className="mt-3">
          <div className="mb-1.5 text-[11px] font-semibold text-faint">{a.sources}</div>
          <ul className="flex flex-col gap-1">
            {answer.sources.map((s, i) => (
              <li key={i}>
                <SourceLine source={s} seek={onSeek(s.start_ms)} />
              </li>
            ))}
          </ul>
        </div>
      )}
      {answer.found && answer.sources.length === 0 && (
        <p className="mt-2 text-[12px] text-muted">{a.noSource}</p>
      )}
      {answer.omitted && (
        <p className="mt-2 text-[12px] text-muted">
          {a.omitted(formatTimestamp(answer.omitted.start_ms), formatTimestamp(answer.omitted.end_ms))}
        </p>
      )}
    </>
  );
}

function SourceLine({ source, seek }: { source: AskSource; seek: (() => void) | undefined }) {
  const time = formatTimestamp(source.start_ms);
  const body = (
    <>
      <span className="mr-1.5 rounded-tag bg-cyan/12 px-1.5 py-0.5 font-mono text-[11px] text-teal">{time}</span>
      {source.speaker && <span className="mr-1.5 text-[12px] font-semibold text-sub">{source.speaker}</span>}
      <span className="text-[13px] text-body">{source.text}</span>
    </>
  );
  if (!seek) return <div className="px-1.5 py-1">{body}</div>;
  return (
    <button
      type="button"
      onClick={seek}
      aria-label={[time, source.speaker, source.text].filter(Boolean).join(" ")}
      className="w-full rounded-tag px-1.5 py-1 text-left transition-colors hover:bg-hover"
    >
      {body}
    </button>
  );
}
