// Show each answer with playable source quotes (#37).
import type { AskEntry, AskedSet } from "@/lib/asks";
import { formatTimestamp, type AskAnswer, type AskSource, type MeetingsAnswer, type Progress } from "@/lib/types";
import { translateError, useI18n } from "@/i18n";
import { Spinner } from "@/components/ui";
import type { AskAbout } from "./AskDrawer";

export function AskThread({
  entries,
  progress,
  about,
}: {
  /** Oldest first. */
  entries: readonly AskEntry[];
  /** Latest ask://progress or null. */
  progress: Progress | null;
  about: AskAbout;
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
              <AnyAnswer answer={e.answer} about={about} />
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
  // Omit percentages for unknown download sizes.
  const label =
    progress?.stage === "queued"
      ? tm.progressQueued
      : progress?.stage === "download_llm" && progress.total
        ? tm.progressDownload(Math.min(100, Math.round((progress.done / progress.total) * 100)))
        : t.detail.ask.working;
  // Announce stage and download changes via the live list.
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

function AnyAnswer({ answer, about }: { answer: AskAnswer | MeetingsAnswer; about: AskAbout }) {
  if ("meetings" in answer) return "meetings" in about ? <FromMeetings answer={answer} about={about} /> : null;
  return "meetings" in about ? null : <Answer answer={answer} onSeek={about.onSeek} />;
}

function FromMeetings({ answer, about }: { answer: MeetingsAnswer; about: Extract<AskAbout, AskedSet> }) {
  const { t } = useI18n();
  const a = t.history.ask;
  const rows = [...answer.meetings]
    .sort((x, y) => x.number - y.number)
    .flatMap(({ number, recording_id, stale }) => {
      const meeting = about.meetings.find((m) => m.recording_id === recording_id);
      return meeting ? [{ number, meeting, stale }] : [];
    });
  return (
    <>
      <p className="whitespace-pre-wrap">{answer.text}</p>
      {rows.length > 0 && (
        <div className="mt-3">
          <div className="mb-1.5 text-[11px] font-semibold text-faint">{a.sources}</div>
          <ul className="flex flex-col gap-1">
            {rows.map(({ number, meeting, stale }) => (
              <li key={number}>
                <MeetingLine number={number} day={meeting.day} title={meeting.title} stale={stale} open={about.onOpen(meeting.recording_id)} />
              </li>
            ))}
          </ul>
        </div>
      )}
      {answer.found && rows.length === 0 && <p className="mt-2 text-[12px] text-muted">{a.noSource}</p>}
      {answer.left_out > 0 && <p className="mt-2 text-[12px] text-muted">{a.leftOut(answer.left_out)}</p>}
      {answer.cut && <p className="mt-2 text-[12px] text-muted">{a.cut}</p>}
    </>
  );
}

type MeetingLineProps = { number: number; day: string; title: string; stale: boolean; open: (() => void) | undefined };

function MeetingLine({ number, day, title, stale, open }: MeetingLineProps) {
  const { t } = useI18n();
  const body = (
    <>
      <span className="mr-1.5 rounded-tag bg-cyan/12 px-1.5 py-0.5 font-mono text-[11px] text-teal">[{number}]</span>
      <span className="mr-1.5 font-mono text-[11px] text-muted">{day}</span>
      <span className="text-[13px] text-body">{title}</span>
      {stale && (
        <span title={t.detail.summaryStaleTitle} className="ml-1.5 rounded-full bg-amber/15 px-2 py-0.5 text-[11px] font-medium text-amber">
          {t.detail.summaryStale}
        </span>
      )}
    </>
  );
  if (!open) return <div className="px-1.5 py-1">{body}</div>;
  return (
    <button type="button" onClick={open} className="w-full rounded-tag px-1.5 py-1 text-left transition-colors hover:bg-hover">
      {body}
    </button>
  );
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
