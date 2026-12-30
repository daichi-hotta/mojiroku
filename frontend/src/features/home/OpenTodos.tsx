// Home tasks across recordings (#343).
import { useEffect, useState } from "react";
import { onRestored } from "@/features/backup/backupWork";
import { onSummarySaved } from "@/lib/inflightSummaries";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { listOpenActionItems, setActionItemDone } from "@/lib/tauri";
import { recordingTitle, type OpenActionItem } from "@/lib/types";
import { SectionLabel, TodoCheck } from "@/components/ui";
import { CheckIcon } from "@/components/icons";
import { cx } from "@/lib/cx";
import { useOpenSource } from "@/lib/useOpenSource";

/** Limit initial rows to keep older tasks compact. */
const FIRST_ROWS = 5;

const keyOf = (a: OpenActionItem) => `${a.recording_id}\n${a.template_id}\n${a.index}`;

/**
 * Load from all recordings by default.
 */
export function OpenTodos({
  load: source = listOpenActionItems,
  initial,
  heading,
  empty,
}: { load?: () => Promise<OpenActionItem[]>; initial?: OpenActionItem[]; heading?: string; empty?: string } = {}) {
  const { toast } = useApp();
  const openSource = useOpenSource();
  const { t, lang } = useI18n();
  const [items, setItems] = useState<OpenActionItem[]>(initial ?? []);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<Set<string>>(new Set());
  const [pending, setPending] = useState<Set<string>>(new Set());
  const [showAll, setShowAll] = useState(false);
  const load = () =>
    source()
      .then(setItems)
      .catch((e) => setError(translateError(e, t)));
  useEffect(() => {
    if (initial) return;
    void load();
    const again = () => {
      setDone(new Set());
      void load();
    };
    const stops = [onSummarySaved(again), onRestored(again)];
    return () => stops.forEach((stop) => stop());
    // Reload on home entry or regeneration.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const toggle = async (a: OpenActionItem, value: boolean) => {
    const key = keyOf(a);
    if (pending.has(key)) return;
    const edit = (set: Set<string>, on: boolean) => {
      const next = new Set(set);
      if (on) next.add(key);
      else next.delete(key);
      return next;
    };
    setPending((p) => edit(p, true));
    setDone((d) => edit(d, value));
    try {
      await setActionItemDone(a.recording_id, a.template_id, a.index, a.text, value);
    } catch (e) {
      setDone((d) => edit(d, !value));
      toast(translateError(e, t), "error");
      // Refresh if a row may now refer to another task.
      if (String(e).startsWith("error.action_item.changed")) {
        setDone(new Set());
        void load();
      }
    } finally {
      setPending((p) => edit(p, false));
    }
  };

  if (!error && items.length === 0 && empty === undefined) return null;
  const shown = showAll ? items : items.slice(0, FIRST_ROWS);
  const count = !error && <span className="font-normal text-muted tnum">{items.length - done.size}</span>;
  return (
    <section>
      {heading !== undefined ? (
        <div className="mb-2">
          <SectionLabel>
            {heading} {count}
          </SectionLabel>
        </div>
      ) : (
        <h2 className="mb-2 flex items-center gap-2 text-[13px] font-semibold text-sub">
          <CheckIcon size={14} />
          {t.home.todos} {count}
        </h2>
      )}
      {error ? (
        <p className="px-1 text-[13px] text-muted">{error}</p>
      ) : items.length === 0 ? (
        <p className="px-1 text-[13px] text-muted">{empty}</p>
      ) : (
        <ul className="overflow-hidden rounded-card border border-border bg-surface-2">
          {shown.map((a, i) => (
            <li
              key={keyOf(a)}
              className={cx("flex items-start gap-3 px-4 py-2.5 text-[14px] text-speech", i > 0 && "border-t border-line")}
            >
              <TodoCheck
                text={a.text}
                done={done.has(keyOf(a))}
                disabled={pending.has(keyOf(a))}
                onChange={(value) => void toggle(a, value)}
              />
              {(a.assignee || a.due) && (
                <span className="shrink-0 pt-0.5 text-[12px] text-muted">{[a.assignee, a.due].filter(Boolean).join(" · ")}</span>
              )}
              <button
                onClick={() => void openSource(a.recording_id, a.text)}
                title={t.digest.openSource}
                className="max-w-[180px] shrink-0 truncate pt-0.5 text-[12px] text-sub hover:text-ink hover:underline"
              >
                {recordingTitle(
                  { id: a.recording_id, title: a.recording_title, created_at: a.recording_created_at, source_type: a.recording_source_type ?? "file", duration_ms: a.recording_duration_ms ?? 0, sample_rate: 0 },
                  lang,
                )}
              </button>
            </li>
          ))}
          {items.length > shown.length && (
            <li className="border-t border-line px-4 py-2">
              <button onClick={() => setShowAll(true)} className="text-[12px] text-sub hover:text-ink">
                {t.home.todosMore(items.length - shown.length)}
              </button>
            </li>
          )}
        </ul>
      )}
    </section>
  );
}
