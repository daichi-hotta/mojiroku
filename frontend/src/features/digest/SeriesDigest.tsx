// Recurring meeting digest (#428, #38).
import { useEffect, useState } from "react";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { seriesDigest } from "@/lib/tauri";
import { useOpenSource } from "@/lib/useOpenSource";
import { formatDateShort, type SeriesDigest as Digest } from "@/lib/types";
import { SectionLabel, Spinner } from "@/components/ui";
import { OpenTodos } from "@/features/home/OpenTodos";
import { cx } from "@/lib/cx";

export function SeriesDigest({ recordingId }: { recordingId: string }) {
  const { navigate } = useApp();
  const { t } = useI18n();
  const [digest, setDigest] = useState<Digest | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setDigest(undefined);
    setError(null);
    seriesDigest(recordingId)
      .then((d) => live && setDigest(d))
      .catch((e) => live && setError(translateError(e, t)));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recordingId]);

  // Use the loaded open_items for tasks.
  const loadTodos = () =>
    seriesDigest(recordingId).then((d) => {
      setDigest(d);
      return d?.open_items ?? [];
    });
  return (
    <>
      <div className="mx-auto max-w-[760px] px-8 pt-6">
        <button
          onClick={() => navigate({ view: "detail", id: recordingId })}
          className="text-[13px] text-sub transition-colors hover:text-ink"
        >
          <span aria-hidden>← </span>
          {t.digest.back}
        </button>
      </div>
      {error ? (
        <p className="px-8 py-10 text-center text-[13px] text-muted">{error}</p>
      ) : digest === undefined ? (
        <div className="flex justify-center py-10">
          <Spinner size={22} />
        </div>
      ) : digest === null ? (
        <p className="px-8 py-10 text-center text-[13px] text-muted">{t.digest.none}</p>
      ) : (
        <SeriesDigestBody digest={digest} loadTodos={loadTodos} />
      )}
    </>
  );
}

/** Render an already loaded digest. */
export function SeriesDigestBody({ digest, loadTodos }: { digest: Digest; loadTodos: () => Promise<Digest["open_items"]> }) {
  const { navigate, toast } = useApp();
  const { t, lang } = useI18n();
  const openSource = useOpenSource();
  const openDecision = async (recordingId: string, text: string) => {
    if (!(await openSource(recordingId, text))) toast(t.digest.noSource, "info");
  };
  const withDecisions = digest.sessions
    .map((s) => ({ session: s, items: digest.decisions.filter((d) => d.recording_id === s.recording_id) }))
    .filter((g) => g.items.length > 0);
  return (
    <div className="mx-auto flex max-w-[760px] flex-col gap-7 px-8 pb-10 pt-4">
      <header>
        <h1 className="text-[18px] font-bold text-ink">{digest.title}</h1>
        <p className="mt-1 text-[13px] text-muted">
          {t.digest.note(digest.total)}
          {digest.total > digest.sessions.length && ` ${t.digest.newest(digest.sessions.length)}`}
        </p>
      </header>

      <section>
        <SectionLabel>{t.digest.sessions}</SectionLabel>
        <ul className="mt-2 overflow-hidden rounded-card border border-border bg-surface-2">
          {digest.sessions.map((s, i) => (
            <li key={s.recording_id} className={cx(i > 0 && "border-t border-line")}>
              <button
                onClick={() => navigate({ view: "detail", id: s.recording_id })}
                className="flex w-full items-baseline gap-3 px-4 py-2.5 text-left hover:bg-hover"
              >
                <span className="w-[120px] shrink-0 text-[12px] text-muted tnum">{formatDateShort(s.created_at, lang)}</span>
                <span className="min-w-0 truncate text-[14px] text-speech">{s.title}</span>
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section>
        <SectionLabel>{t.digest.decisions}</SectionLabel>
        {withDecisions.length === 0 ? (
          <p className="mt-2 px-1 text-[13px] text-muted">{t.digest.noDecisions}</p>
        ) : (
          <div className="mt-2 flex flex-col gap-4">
            {withDecisions.map(({ session, items }) => (
              <div key={session.recording_id}>
                <div className="text-[12px] text-sub">
                  {formatDateShort(session.created_at, lang)} · {session.title}
                </div>
                <ul className="mt-1 list-disc pl-5 text-[14px] text-speech">
                  {items.map((d, i) => (
                    <li key={i}>
                      <button
                        onClick={() => void openDecision(d.recording_id, d.text)}
                        title={t.digest.openSource}
                        className="text-left hover:text-ink hover:underline"
                      >
                        {d.text}
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        )}
      </section>

      <OpenTodos initial={digest.open_items} load={loadTodos} heading={t.digest.todos} empty={t.digest.noTodos} />
    </div>
  );
}
