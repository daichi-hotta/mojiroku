// History and search
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import { useApp } from "@/lib/app";
import { onRestored } from "@/features/backup/backupWork";
import { onSummarySaved } from "@/lib/inflightSummaries";
import { recordingChanged, saveToFolder } from "@/lib/minutesFolder";
import { cx } from "@/lib/cx";
import { translateError, useI18n } from "@/i18n";
import type { Dict } from "@/i18n/ja";
import {
  deleteRecording,
  getSettings,
  listRecordingRows,
  audioServes,
  recordingAudioExports,
  renameRecording,
  searchRecordings,
  oweMinutesFile,
  setTag,
  transcribeRecording,
  useJobUpdate,
} from "@/lib/tauri";
import { getDiarizePref } from "@/lib/prefs";
import type { Route } from "@/lib/app";
import type { Recording, RecordingRow, SearchHit } from "@/lib/types";
import { forgetRecording, lastAsked, type AskedSet } from "@/lib/asks";
import { localDay } from "@/lib/share";
import { useUnsavedText } from "@/lib/unsavedText";
import { AskDrawer } from "@/features/detail/AskDrawer";
import { canStartTranscription, formatDateWeekday, formatDurationHuman, formatMonth, monthOf, recordingState, recordingTitle, startOf } from "@/lib/types";
import { Button, Chip, ConfirmDialog, MoreMenu, Spinner } from "@/components/ui";
import { EmptyState, RecordingStateBadge, SourceIcon } from "@/components/composite";
import { CheckIcon, ChevronDownIcon, ClockIcon, PencilIcon, SearchIcon, TagIcon, TrashIcon, UsersIcon, XIcon } from "@/components/icons";
import { SelectionBar } from "./components/SelectionBar";

type Filter = "all" | "week" | "untranscribed";
/** More than these wait behind a button. */
const MAX_TAGS_SHOWN = 12;
const WEEK_MS = 7 * 24 * 60 * 60 * 1000;

// A deletion or a start of several goes on when the history is left (#641). At its end the history that is open
// then loads its list again.
const openViews = new Set<() => Promise<void>>();
const reloadOpenViews = () => Promise.all([...openViews].map((reload) => reload()));
// Also a history opened meanwhile is busy, so that the two do not meet on the same recording.
let atWork = false;

/** Queue the transcription. Returns why it cannot start, or null once it is queued. */
async function startTranscription({ id, source_type }: RecordingRow["recording"], t: Dict): Promise<string | null> {
  try {
    const audio = await recordingAudioExports(id);
    if (!audioServes("transcribe", source_type, audio)) {
      return audio.kinds.length ? translateError("error.job.no_pertrack", t) : t.detail.share.audioMissing;
    }
    await transcribeRecording(id, getDiarizePref());
    return null;
  } catch (e) {
    return translateError(e, t);
  }
}

// Highlight bracketed FTS5 matches.
function highlight(snippet: string): ReactNode[] {
  const parts: ReactNode[] = [];
  const re = /\[([^\]]*)\]/g;
  let last = 0;
  let key = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(snippet)) !== null) {
    if (m.index > last) parts.push(snippet.slice(last, m.index));
    parts.push(
      <mark
        key={key++}
        className="rounded-sm bg-brand/28 px-0.5 text-brand-tint"
      >
        {m[1]}
      </mark>,
    );
    last = re.lastIndex;
  }
  if (last < snippet.length) parts.push(snippet.slice(last));
  return parts;
}

export function HistoryView({ person: openedFor }: { person?: Route["person"] }) {
  const { navigate, toast, refreshRecents } = useApp();
  const { t, lang } = useI18n();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [chosenTag, setChosenTag] = useState<string | null>(null);
  const [chosenMonth, setChosenMonth] = useState<string | null>(null);
  const [person, setPerson] = useState(openedFor);
  useEffect(() => setPerson(openedFor), [openedFor]);
  const [allTags, setAllTags] = useState(false);
  const [tagsOpen, setTagsOpen] = useState(false);
  // Chosen recordings whose tags were changed. They stay in the list, whatever tag it is filtered by.
  const [kept, setKept] = useState<Set<string>>(new Set());
  // Null only while loading for the first time.
  const [items, setItems] = useState<SearchHit[] | null>(null);
  // The query that `items` belongs to. The field can already hold another one.
  const [itemsQuery, setItemsQuery] = useState("");
  // Confirm permanent deletion of these.
  const [pending, setPending] = useState<SearchHit[]>([]);
  const [deleting, setDeleting] = useState(false);
  const [busy, setBusy] = useState(atWork);
  // IDs of the chosen recordings (#637). Null while the cards open recordings.
  const [chosen, setChosen] = useState<Set<string> | null>(null);
  // What the drawer asks about (ADR-0096).
  const [asking, setAsking] = useState<AskedSet | null>(null);
  const [askOpen, setAskOpen] = useState(false);
  // Edit one title inline.
  const [editing, setEditing] = useState<string | null>(null);
  const [editValue, setEditValue] = useState("");
  const [savingRename, setSavingRename] = useState(false);
  const reqId = useRef(0);
  // Aggregate statuses for filtering.
  const [rowsById, setRowsById] = useState<Map<string, RecordingRow>>(new Map());

  const searching = query.trim().length > 0;
  // The most used first.
  const tags = useMemo(() => {
    const uses = new Map<string, number>();
    for (const row of rowsById.values()) for (const name of row.tags) uses.set(name, (uses.get(name) ?? 0) + 1);
    return [...uses].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([name]) => name);
  }, [rowsById]);
  // A tag that no recording has any more filters nothing.
  const tag = chosenTag !== null && tags.includes(chosenTag) ? chosenTag : null;
  // Or the filter would come back by itself when a recording gets the tag again.
  useEffect(() => {
    if (chosenTag !== null && tag === null) setChosenTag(null);
  }, [chosenTag, tag]);
  const shownTags = allTags ? tags : tags.filter((name, i) => i < MAX_TAGS_SHOWN || name === tag);

  // The months that have recordings, the newest first.
  const months = useMemo(() => {
    const found = new Set<string>();
    for (const row of rowsById.values()) {
      const month = monthOf(row.recording);
      if (month) found.add(month);
    }
    return [...found].sort().reverse();
  }, [rowsById]);
  // As with the tags: a month without recordings filters nothing, and does not come back by itself.
  const month = chosenMonth !== null && months.includes(chosenMonth) ? chosenMonth : null;
  useEffect(() => {
    if (chosenMonth !== null && month === null) setChosenMonth(null);
  }, [chosenMonth, month]);

  const load = useCallback(
    async (q: string) => {
      const my = ++reqId.current;
      try {
        const trimmed = q.trim();
        const [rows, hits] = await Promise.all([
          listRecordingRows(),
          trimmed ? searchRecordings(trimmed) : Promise.resolve(null),
        ]);
        const next: SearchHit[] = hits ?? rows.map((r) => ({ recording: r.recording, snippet: "" }));
        if (my === reqId.current) {
          setRowsById(new Map(rows.map((r) => [r.recording.id, r])));
          setItems(next);
          setItemsQuery(trimmed);
        }
      } catch (e) {
        if (my === reqId.current) toast(translateError(e, t), "error");
      }
    },
    [toast, t],
  );

  // Refresh after job completion or failure.
  useJobUpdate((u) => {
    if (u.status !== "running") void load(query);
  });

  useEffect(() => onSummarySaved(() => void load(query)), [query, load]);
  useEffect(() => onRestored(() => void load(query)), [query, load]);

  // Debounce searches by 250 ms.
  useEffect(() => {
    const t = setTimeout(() => load(query), 250);
    return () => clearTimeout(t);
  }, [query, load]);

  useEffect(() => {
    const reload = async () => {
      await load(query);
      setBusy(atWork);
    };
    openViews.add(reload);
    return () => void openViews.delete(reload);
  }, [query, load]);

  const confirmRemove = useCallback(async () => {
    if (atWork) return;
    atWork = true;
    setBusy(true);
    setDeleting(true);
    const left: string[] = [];
    let reason = "";
    for (const { recording } of pending) {
      try {
        await deleteRecording(recording.id);
        forgetRecording(recording.id);
      } catch (e) {
        if (left.length === 0) reason = translateError(e, t);
        left.push(recording.id);
      }
    }
    if (chosen) setChosen(new Set(left));
    atWork = false;
    // Also after a failure: its job was stopped.
    await reloadOpenViews();
    refreshRecents();
    if (left.length === 0) toast(t.history.deleted, "success");
    else toast(chosen ? t.history.deleteLeft(left.length, reason) : reason, "error");
    // The question about one card stays open after a failure.
    if (chosen || left.length === 0) setPending([]);
    setDeleting(false);
  }, [pending, chosen, refreshRecents, toast, t]);

  const chosenRows = useMemo(
    () => [...(chosen ?? [])].flatMap((id) => rowsById.get(id) ?? []),
    [chosen, rowsById],
  );
  const commonTags = tags.filter((name) => chosenRows.length > 0 && chosenRows.every((row) => row.tags.includes(name)));
  const partlyTags = tags.filter((name) => !commonTags.includes(name) && chosenRows.some((row) => row.tags.includes(name)));
  const tagChosen = async (name: string, on: boolean): Promise<boolean> => {
    if (atWork) return false;
    atWork = true;
    setBusy(true);
    setKept((ids) => new Set([...ids, ...chosenRows.map((row) => row.recording.id)]));
    let left = 0;
    let reason = "";
    const changed: string[] = [];
    for (const { recording } of chosenRows) {
      try {
        await setTag(recording.id, name, on);
        changed.push(recording.id);
        // At once, because the app may quit before the last one. A failure shows below.
        await oweMinutesFile(recording.id, false).catch(() => {});
      } catch (e) {
        if (left++ === 0) reason = translateError(e, t);
      }
    }
    recordingChanged(changed);
    atWork = false;
    await reloadOpenViews();
    if (left > 0) toast(t.tags.left(left, reason), "error");
    return left === 0;
  };

  const beginEdit = useCallback((h: SearchHit) => {
    setEditing(h.recording.id);
    setEditValue(h.recording.title ?? "");
  }, []);

  const cancelEdit = useCallback(() => {
    setEditing(null);
    setEditValue("");
  }, []);

  const saveRename = useCallback(
    async (id: string) => {
      if (savingRename) return;
      setSavingRename(true);
      try {
        await renameRecording(id, editValue);
        recordingChanged(id);
        setEditing(null);
        setEditValue("");
        await load(query);
        refreshRecents();
        toast(t.history.renamed, "success");
      } catch (e) {
        toast(translateError(e, t), "error");
      } finally {
        setSavingRename(false);
      }
    },
    [savingRename, editValue, load, query, refreshRecents, toast, t],
  );

  // Start transcription from history.
  const [transcribing, setTranscribing] = useState<string | null>(null);
  const transcribe = useCallback(
    async (recording: RecordingRow["recording"]) => {
      if (atWork) return;
      atWork = true;
      setBusy(true);
      setTranscribing(recording.id);
      const reason = await startTranscription(recording, t);
      atWork = false;
      if (reason !== null) toast(reason, "error");
      await reloadOpenViews();
      if (reason === null) refreshRecents();
      setTranscribing(null);
    },
    [refreshRecents, toast, t],
  );

  // A search result opens at the words it was found by (#614).
  const open = (h: SearchHit) => navigate({ view: "detail", id: h.recording.id, find: itemsQuery || undefined, note: h.in_note });

  const choosing = chosen !== null;
  // Kept until the choosing ends or something else is looked for.
  useEffect(() => setKept((ids) => (ids.size > 0 ? new Set() : ids)), [choosing, chosenTag, chosenMonth, person, filter, query]);
  // Filter small result sets locally.
  const filtered = useMemo(() => {
    const all = items ?? [];
    const inMonth = month === null ? all : all.filter((h) => monthOf(h.recording) === month);
    const withPerson = person ? inMonth.filter((h) => rowsById.get(h.recording.id)?.people.includes(person.id)) : inMonth;
    const list = tag === null ? withPerson : withPerson.filter((h) => rowsById.get(h.recording.id)?.tags.includes(tag) || kept.has(h.recording.id));
    if (filter === "all") return list;
    if (filter === "week") {
      const since = Date.now() - WEEK_MS;
      return list.filter((h) => new Date(h.recording.created_at).getTime() >= since);
    }
    return list.filter((h) => {
      const row = rowsById.get(h.recording.id);
      return !!row && canStartTranscription(row);
    });
  }, [items, filter, rowsById, tag, month, person, kept]);

  // A search or a filter can hide the title that is being edited.
  useUnsavedText(filtered.some(({ recording: r }) => r.id === editing && editValue !== (r.title ?? "")));

  const count = filtered.length;

  const startable = filtered.flatMap((h) => {
    const row = chosen?.has(h.recording.id) ? rowsById.get(h.recording.id) : undefined;
    return row && canStartTranscription(row) ? [row.recording] : [];
  });

  const transcribeChosen = async () => {
    if (!chosen || atWork) return;
    atWork = true;
    setBusy(true);
    let started = 0;
    let firstReason = "";
    for (const recording of startable) {
      // It may have been started or deleted elsewhere since the click.
      const rows = await listRecordingRows().catch(() => null);
      if (rows && !rows.some((r) => r.recording.id === recording.id && canStartTranscription(r))) continue;
      const reason = await startTranscription(recording, t);
      if (reason === null) started++;
      else firstReason ||= reason;
    }
    setChosen((c) => c && new Set());
    atWork = false;
    await reloadOpenViews();
    refreshRecents();
    toast(t.history.transcribeStarted(started, chosen.size - started, firstReason), firstReason || started === 0 ? "error" : "success");
  };

  // Asked each time the choosing begins, because the settings are another page.
  const [hasFolder, setHasFolder] = useState(false);
  useEffect(() => {
    if (choosing) getSettings().then((s) => setHasFolder(!!s.minutes_folder), () => setHasFolder(false));
  }, [choosing]);
  const withMinutes = chosenRows.filter((row) => row.summary_count > 0);
  const saveChosen = async () => {
    if (atWork) return;
    atWork = true;
    setBusy(true);
    const { saved, gone, errors } = await saveToFolder(withMinutes.map((row) => row.recording.id), lang);
    atWork = false;
    await reloadOpenViews();
    if (errors.length > 0) toast(t.history.saveLeft(errors.length, translateError(errors[0], t)), "error");
    else toast(t.history.savedChosen(saved, chosenRows.length - saved - gone, gone), saved > 0 ? "success" : "info");
  };

  // An imported file has only the day on which it was added, and the model has to know that too.
  const asked = (rec: Recording) => {
    const [day, imported] = [localDay(rec), rec.source_type === "file"];
    return { recording_id: rec.id, day: imported ? t.history.ask.added(day) : day, title: recordingTitle(rec, lang), imported };
  };
  const askChosen = () => {
    const meetings = withMinutes
      .map((row) => row.recording)
      // By their start, which also gives the day: the model takes the later one as newer.
      .sort((a, b) => Date.parse(startOf(a)) - Date.parse(startOf(b)) || a.id.localeCompare(b.id))
      .map(asked);
    setAsking({ meetings, without: chosenRows.length - meetings.length });
    setAskOpen(true);
  };
  const last = lastAsked();
  const askAgain = ({ meetings, without }: AskedSet) => {
    // They can have another title by now.
    const now = meetings.map((m) => {
      const row = rowsById.get(m.recording_id);
      return row ? asked(row.recording) : m;
    });
    setAsking({ meetings: now, without });
    setAskOpen(true);
  };

  // Nothing out of sight stays chosen or is deleted, not even when a search ends behind the question.
  useEffect(() => {
    const shown = new Set(filtered.map((h) => h.recording.id));
    // The same set when nothing goes, because the list depends on it.
    setChosen((c) => (c && [...c].some((id) => !shown.has(id)) ? new Set([...c].filter((id) => shown.has(id))) : c));
    if (!deleting) setPending((p) => p.filter((h) => shown.has(h.recording.id)));
  }, [filtered, deleting]);

  const toggleChosen = (id: string) => {
    if (busy) return;
    setChosen((c) => {
      const next = new Set(c);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  };

  // Escape closes the question or the tags first. An input method keeps its Escape.
  const escapeLeaves = chosen !== null && pending.length === 0 && !busy && !tagsOpen && !askOpen;
  useEffect(() => {
    if (!escapeLeaves) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.isComposing && e.keyCode !== 229) setChosen(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [escapeLeaves]);

  return (
    // Behind the question nothing can change what it is about, not even the keyboard. The dialog is outside.
    <div className="mx-auto flex max-w-[840px] flex-col gap-0 px-8 py-8">
      <h1 className="mb-4 text-[18px] font-bold text-ink">{t.history.title}</h1>

      {/* Search bar */}
      <div className="flex items-center gap-2.5 rounded-ctl border border-border-3 bg-surface-2 px-4 py-3">
        <SearchIcon size={16} className="shrink-0 text-faint" />
        <input
          value={query}
          disabled={busy}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t.history.searchPlaceholder}
          className="min-w-0 flex-1 bg-transparent text-[14px] text-ink outline-none placeholder:text-faint"
        />
        {query && (
          <button
            onClick={() => setQuery("")}
            disabled={busy}
            aria-label={t.history.clearSearch}
            className="shrink-0 text-dim transition-colors hover:text-body"
          >
            <XIcon size={16} />
          </button>
        )}
      </div>

      {/* Filter chips */}
      <div className="my-4 flex flex-wrap items-center gap-1.5">
        <Chip active={filter === "all"} onClick={() => setFilter("all")}>
          {t.history.filters.all}
        </Chip>
        <Chip
          active={filter === "week"}
          onClick={() => {
            setFilter("week");
            setChosenMonth(null);
          }}
        >
          {t.history.filters.week}
        </Chip>
        <Chip active={filter === "untranscribed"} onClick={() => setFilter("untranscribed")}>
          {t.history.filters.untranscribed}
        </Chip>
        {months.length > 1 && (
          <span className="relative">
            <select
              aria-label={t.history.month}
              value={month ?? ""}
              onChange={(e) => {
                setChosenMonth(e.target.value || null);
                // An earlier month has nothing from this week.
                if (e.target.value && filter === "week") setFilter("all");
              }}
              className={cx(
                "appearance-none rounded-full border py-1 pl-3 pr-7 text-[13px] transition-colors",
                month !== null ? "border-brand/60 bg-brand/16 text-brand-lighter" : "border-border-2 bg-transparent text-sub hover:bg-hover hover:text-body",
              )}
            >
              <option value="">{t.history.allMonths}</option>
              {months.map((m) => (
                <option key={m} value={m}>
                  {formatMonth(m, lang)}
                </option>
              ))}
            </select>
            <ChevronDownIcon size={12} className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-faint" />
          </span>
        )}
        {items && count > 0 && (
          <span className="ml-auto self-center font-mono text-[11px] text-dim tnum">
            {searching ? t.history.countMatch(count) : t.history.count(count)}
          </span>
        )}
        {last && !chosen && (
          <Button size="sm" variant="ghost" onClick={() => askAgain(last)}>
            {t.history.ask.again}
          </Button>
        )}
        {count > 0 && !chosen && (
          <Button size="sm" variant="ghost" onClick={() => (cancelEdit(), setChosen(new Set()))}>
            {t.history.select}
          </Button>
        )}
      </div>

      {person && (
        <div className="-mt-2 mb-4 flex items-center gap-1.5">
          <UsersIcon size={13} className="mr-0.5 shrink-0 text-dim" />
          <button
            onClick={() => setPerson(undefined)}
            aria-label={t.history.clearPerson(person.name)}
            title={t.history.clearPerson(person.name)}
            className="flex min-w-0 items-center gap-1.5 rounded-full border border-brand/60 bg-brand/16 px-3 py-1 text-[13px] text-brand-lighter"
          >
            <span className="truncate">{person.name}</span>
            <XIcon size={12} className="shrink-0" />
          </button>
        </div>
      )}

      {tags.length > 0 && (
        <div role="group" aria-label={t.tags.label} className="-mt-2 mb-4 flex flex-wrap items-center gap-1.5">
          <TagIcon size={13} className="mr-0.5 shrink-0 text-dim" />
          {shownTags.map((name) => (
            <Chip key={name} active={name === tag} pressed={name === tag} onClick={() => setChosenTag(name === tag ? null : name)}>
              {name}
            </Chip>
          ))}
          {shownTags.length < tags.length && (
            <Button size="sm" variant="ghost" onClick={() => setAllTags(true)}>
              {t.tags.more(tags.length - shownTags.length)}
            </Button>
          )}
        </div>
      )}

      {chosen && (
        <SelectionBar
          count={chosen.size}
          busy={busy}
          canTranscribe={startable.length > 0 && transcribing === null}
          canAsk={withMinutes.length > 0}
          canSave={hasFolder ? withMinutes.length > 0 : null}
          allChosen={chosen.size === count}
          tags={commonTags}
          partlyTags={partlyTags}
          knownTags={tags}
          onTag={tagChosen}
          onTagsOpen={setTagsOpen}
          onSelectAll={() => setChosen(new Set(filtered.map((h) => h.recording.id)))}
          onTranscribe={() => void transcribeChosen()}
          onAsk={askChosen}
          onSave={() => void saveChosen()}
          onDelete={() => setPending(filtered.filter((h) => chosen.has(h.recording.id)))}
          onDone={() => setChosen(null)}
        />
      )}

      {/* Results */}
      {items === null ? (
        <div className="flex items-center justify-center gap-2 py-16 text-[13px] text-muted">
          <Spinner size={16} /> {t.common.loading}
        </div>
      ) : count === 0 ? (
        <EmptyState
          icon={<ClockIcon size={28} />}
          title={
            items.length > 0
              ? t.history.empty.noneFiltered
              : searching
                ? t.history.empty.noMatch(query.trim())
                : t.history.empty.none
          }
          hint={items.length > 0 || searching ? undefined : t.history.empty.hint}
        />
      ) : (
        <div className="flex flex-col gap-2.5">
          {filtered.map((h) => {
            const r = h.recording;
            const isEditing = editing === r.id;
            const row = rowsById.get(r.id);
            const state = row ? recordingState(row) : null;
            return (
              <div
                key={r.id}
                onClick={() => {
                  if (chosen) toggleChosen(r.id);
                  else if (!isEditing) open(h);
                }}
                className={cx(
                  "group relative rounded-card border bg-surface px-[17px] py-[15px] transition-colors",
                  isEditing
                    ? "cursor-default border-brand/60 ring-[3px] ring-brand/16"
                    : chosen?.has(r.id)
                      ? "cursor-pointer border-brand/60 hover:bg-hover"
                      : "cursor-pointer border-border hover:bg-hover",
                )}
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="flex min-w-0 flex-1 items-center gap-2">
                    {chosen && (
                      <input
                        type="checkbox"
                        checked={chosen.has(r.id)}
                        disabled={busy}
                        aria-label={recordingTitle(r, lang)}
                        onClick={(e) => e.stopPropagation()}
                        onChange={() => toggleChosen(r.id)}
                        className="h-4 w-4 shrink-0 cursor-pointer accent-brand"
                      />
                    )}
                    <SourceIcon type={r.source_type} />
                    {chosen ? (
                      <span className="min-w-0 truncate text-[14px] font-semibold text-ink">{recordingTitle(r, lang)}</span>
                    ) : isEditing ? (
                      // Edit the title in place without shifting the row.
                      <input
                        autoFocus
                        onFocus={(e) => e.currentTarget.select()}
                        value={editValue}
                        aria-label={t.history.renameTitle}
                        onChange={(e) => setEditValue(e.target.value)}
                        onClick={(e) => e.stopPropagation()}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void saveRename(r.id);
                          } else if (e.key === "Escape") {
                            e.preventDefault();
                            cancelEdit();
                          }
                        }}
                        placeholder={recordingTitle({ ...r, title: null }, lang)}
                        className="min-w-0 flex-1 bg-transparent text-[14px] font-semibold text-ink caret-brand outline-none selection:bg-brand/38"
                        // Use the purple card border for focus.
                        style={{ outline: "none" }}
                      />
                    ) : (
                      // Click anywhere or use the title button with a keyboard.
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          open(h);
                        }}
                        className="min-w-0 truncate text-left text-[14px] font-semibold text-ink"
                      >
                        {recordingTitle(r, lang)}
                      </button>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    {!chosen && !isEditing && row && canStartTranscription(row) && (
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          void transcribe(row.recording);
                        }}
                        disabled={transcribing !== null || busy}
                        className="mr-2 inline-flex shrink-0 items-center gap-1 rounded-tag border border-brand/40 bg-brand/12 px-2 py-0.5 text-[11px] font-medium text-brand-light transition-colors hover:bg-brand/20 disabled:opacity-50"
                      >
                        {transcribing === r.id && <Spinner size={10} />}
                        {t.history.transcribe}
                      </button>
                    )}
                    {/* Mark processing, failures and empty speech only. */}
                    {!isEditing && state && state !== "untranscribed" && state !== "summarized" && (
                      <RecordingStateBadge state={state} />
                    )}
                    <span className="flex items-center gap-2.5">
                      <span className="text-[12px] text-sub">{formatDateWeekday(startOf(r), lang)}</span>
                      <span className="inline-flex items-center gap-1 rounded-full border border-border-2 bg-surface-2 px-2 py-0.5 text-[11px] text-sub tnum">
                        <ClockIcon size={11} />
                        {formatDurationHuman(r.duration_ms, lang)}
                      </span>
                    </span>
                    {chosen ? null : isEditing ? (
                      <span className="ml-1.5 flex items-center gap-1.5">
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            void saveRename(r.id);
                          }}
                          disabled={savingRename}
                          aria-label={t.common.save}
                          title={t.common.save}
                          className="bg-brand-gradient flex h-7 w-7 items-center justify-center rounded-full text-on-brand disabled:opacity-50"
                        >
                          {savingRename ? <Spinner size={14} /> : <CheckIcon size={15} />}
                        </button>
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            cancelEdit();
                          }}
                          disabled={savingRename}
                          aria-label={t.common.cancel}
                          title={t.common.cancel}
                          className="flex h-7 w-7 items-center justify-center rounded-full border border-border-3 bg-surface-2 text-muted transition-colors hover:text-body disabled:opacity-50"
                        >
                          <XIcon size={14} />
                        </button>
                      </span>
                    ) : (
                      <MoreMenu
                        items={[
                          { label: t.history.rename, icon: <PencilIcon size={14} />, onSelect: () => beginEdit(h) },
                          { label: t.common.delete, icon: <TrashIcon size={14} />, danger: true, disabled: busy, onSelect: () => setPending([h]) },
                        ]}
                      />
                    )}
                  </div>
                </div>
                {row && row.tags.length > 0 && !isEditing && (
                  <div className="mt-1.5 flex flex-wrap gap-x-2 text-[12px] text-muted">
                    {row.tags.map((name) => (
                      <span key={name}>#{name}</span>
                    ))}
                  </div>
                )}
                {h.snippet && !isEditing && (
                  <div className="mt-2 text-[13px] leading-[1.6] text-muted">
                    {highlight(h.snippet)}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {asking && (
        <AskDrawer
          key={asking.meetings.map((m) => m.recording_id).join()}
          open={askOpen}
          onClose={() => setAskOpen(false)}
          title={[t.history.ask.about(asking.meetings.length), asking.without > 0 && t.history.ask.withoutMinutes(asking.without)].filter(Boolean).join(" · ")}
          about={{
            ...asking,
            onOpen: (id) => (rowsById.has(id) ? () => navigate({ view: "detail", id }) : undefined),
          }}
        />
      )}

      <ConfirmDialog
        open={pending.length > 0}
        title={pending.length > 1 ? t.history.deleteManyTitle(pending.length) : t.history.deleteConfirmTitle}
        body={
          pending.length > 1
            ? t.history.deleteManyBody(pending.length)
            : pending[0] && t.history.deleteConfirmBody(recordingTitle(pending[0].recording, lang))
        }
        busy={deleting}
        cancelLabel={t.history.keep}
        onConfirm={confirmRemove}
        onCancel={() => setPending([])}
      />
    </div>
  );
}
