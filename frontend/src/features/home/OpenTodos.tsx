// Home tasks across recordings (#343).
import { useEffect, useState } from "react";
import { onRestored } from "@/features/backup/backupWork";
import { onSummarySaved } from "@/lib/inflightSummaries";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import type { Lang } from "@/lib/types";
import { listOpenActionItems, setActionItemDone } from "@/lib/tauri";
import { recordingTitle, type OpenActionItem } from "@/lib/types";
import { IconButton, SectionLabel, TodoCheck } from "@/components/ui";
import { CheckIcon, ChevronDownIcon, CopyIcon } from "@/components/icons";
import { getOwnTodos, setOwnTodos } from "@/lib/prefs";
import { personKey } from "@/lib/participants";
import { copyText } from "@/lib/share";
import { cx } from "@/lib/cx";
import { useOpenSource } from "@/lib/useOpenSource";

/** Limit initial rows to keep older tasks compact. */
const FIRST_ROWS = 5;

const keyOf = (a: OpenActionItem) => `${a.recording_id}\n${a.template_id}\n${a.index}`;

const titleOf = (a: OpenActionItem, lang: Lang) =>
  recordingTitle(
    { id: a.recording_id, title: a.recording_title, created_at: a.recording_created_at, source_type: a.recording_source_type ?? "file", duration_ms: a.recording_duration_ms ?? 0, sample_rate: 0 },
    lang,
  );

/** A Markdown checklist for another app. */
const checklist = (items: OpenActionItem[], lang: Lang) =>
  items
    .map((a) => {
      const from = [a.assignee, a.due, titleOf(a, lang)].filter(Boolean).join(" · ");
      return `- [ ] ${`${a.text} (${from})`.replace(/\s+/g, " ")}`;
    })
    .join("\n");

/**
 * Load from all recordings by default. Only that list can be narrowed to one person.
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
  const [chosenOwner, setChosenOwner] = useState(() => (getOwnTodos() ? "self" : null));
  const [showUnsure, setShowUnsure] = useState(false);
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
  // 「佐藤 花子」 and 「佐藤花子」 are one person, under the spelling of the newest meeting. What everyone has
  // to do is in the list of each person. The chosen one stays in the menu also without an open to-do.
  const people = items.flatMap((a) => a.people).filter((name) => name !== "everyone");
  const names = [...people, "self", ...(chosenOwner === null ? [] : [chosenOwner])];
  const spelling = new Map(names.reverse().map((name) => [personKey(name), name]));
  const others = [...spelling.values()].filter((name) => name !== "self");
  const owners = ["self", ...others.sort((a, b) => a.localeCompare(b, lang))];
  const owner = heading === undefined && chosenOwner !== null ? (spelling.get(personKey(chosenOwner)) ?? null) : null;
  const ofOwner = (a: OpenActionItem) => a.people.some((name) => name === "everyone" || personKey(name) === personKey(owner ?? ""));
  // Where the minutes name somebody unknown, that can be the chosen person, for example under an old name.
  const unsure = owner === null ? [] : items.filter((a) => !a.owner_is_clear && !ofOwner(a));
  const listed = owner === null ? items : [...items.filter(ofOwner), ...(showUnsure ? unsure : [])];
  const shown = showAll ? listed : listed.slice(0, FIRST_ROWS);
  const isOpen = (a: OpenActionItem) => !done.has(keyOf(a));
  const open = listed.filter(isOpen);
  const openUnsure = unsure.filter(isOpen).length;
  const count = !error && <span className="font-normal text-muted tnum">{open.length}</span>;
  const copy = () =>
    void copyText(checklist(open, lang)).then(
      () => toast(t.home.todosCopied, "success"),
      (e) => toast(t.detail.share.copyFailed(translateError(e, t)), "error"),
    );
  const tools = !error && (
    <span className="ml-auto flex items-center gap-1">
      {heading === undefined && (chosenOwner !== null || people.length > 0) && (
        <span className="relative">
          <select
            aria-label={t.home.todoOwner}
            value={owner ?? ""}
            onChange={(e) => {
              setChosenOwner(e.target.value || null);
              setOwnTodos(e.target.value === "self");
              setShowUnsure(false);
              setShowAll(false);
            }}
            className={cx(
              "max-w-[180px] appearance-none truncate rounded-full border py-1 pl-3 pr-7 text-[12px] transition-colors",
              owner !== null ? "border-brand/60 bg-brand/16 text-brand-lighter" : "border-border-2 bg-transparent text-sub hover:bg-hover hover:text-body",
            )}
          >
            <option value="">{t.home.todosOfAll}</option>
            {owners.map((name) => (
              <option key={name} value={name}>
                {name === "self" ? t.home.todosOfMe : name}
              </option>
            ))}
          </select>
          <ChevronDownIcon size={12} className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-faint" />
        </span>
      )}
      {open.length > 0 && (
        <IconButton label={t.home.copyTodos} onClick={copy}>
          <CopyIcon size={14} />
        </IconButton>
      )}
    </span>
  );
  return (
    <section>
      {heading !== undefined ? (
        <div className="mb-2 flex min-h-8 items-center">
          <SectionLabel>
            {heading} {count}
          </SectionLabel>
          {tools}
        </div>
      ) : (
        <div className="mb-2 flex min-h-8 items-center">
          <h2 className="flex items-center gap-2 text-[13px] font-semibold text-sub">
            <CheckIcon size={14} />
            {t.home.todos} {count}
          </h2>
          {tools}
        </div>
      )}
      {error ? (
        <p className="px-1 text-[13px] text-muted">{error}</p>
      ) : listed.length === 0 ? (
        <p className="px-1 text-[13px] text-muted">{items.length === 0 ? empty : t.home.noTodosOfOne}</p>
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
                {titleOf(a, lang)}
              </button>
            </li>
          ))}
          {listed.length > shown.length && (
            <li className="border-t border-line px-4 py-2">
              <button onClick={() => setShowAll(true)} className="text-[12px] text-sub hover:text-ink">
                {t.home.todosMore(listed.length - shown.length)}
              </button>
            </li>
          )}
        </ul>
      )}
      {!error && !showUnsure && openUnsure > 0 && (
        <button
          onClick={() => {
            setShowUnsure(true);
            setShowAll(true);
          }}
          className="mt-2 px-1 text-[12px] text-sub hover:text-ink"
        >
          {t.home.todosUnsure(openUnsure)}
        </button>
      )}
    </section>
  );
}
