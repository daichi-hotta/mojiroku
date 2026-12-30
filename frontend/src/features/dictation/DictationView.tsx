// Dictation into other apps on its own page (#485, ADR-0065), with its history (#479, ADR-0072).
import { useCallback, useEffect, useRef, useState } from "react";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import {
  countDictations,
  deleteAllDictations,
  deleteDictation,
  DICTATION_PAGE,
  listDictations,
  useDictationAgainProgress,
  useDictationsChanged,
} from "@/lib/tauri";
import type { Dictation } from "@/lib/types";
import { cx } from "@/lib/cx";
import { SearchIcon, SettingsIcon, XIcon } from "@/components/icons";
import { Button, ConfirmDialog, DialogTitle, Drawer, IconButton, Toggle } from "@/components/ui";
import { DictationRow } from "./DictationRow";
import { byDay, withFirstPage, withOpen } from "./dictations";
import { DictationSettings, keyOptions } from "./DictationSettings";
import { AccessSteps } from "./guide/AccessSteps";
import { TryDictation } from "./guide/TryDictation";
import { useDictation } from "./useDictation";
import { usePlayback } from "./usePlayback";

/** What is on the page: the answer to `query`, and whether there are older entries. */
interface Shown {
  query: string;
  items: Dictation[];
  hasOlder: boolean;
}

/** The questions before something is deleted. "off" follows turning the history off. */
type Question = "all" | "off" | Dictation;

export function DictationView() {
  const { t, lang } = useI18n();
  const { toast } = useApp();
  const td = t.dictation;
  const ts = t.settings.dictation;
  const dictation = useDictation();
  const { cfg, enabled, error, needsSetup, needsAccessByHand, ready, justAllowed, forgetJustAllowed, save } = dictation;
  const [showsSettings, setShowsSettings] = useState(false);
  const [question, setQuestion] = useState<Question | null>(null);
  const [deleting, setDeleting] = useState(false);

  const [query, setQuery] = useState("");
  // Null until the history is loaded.
  const [shown, setShown] = useState<Shown | null>(null);
  const [count, setCount] = useState(0);
  // Why the history could not be read, until it can.
  const [problem, setProblem] = useState<unknown>(null);
  const latest = useRef(0);
  const fail = useCallback((e: unknown) => toast(translateError(e, t), "error"), [toast, t]);
  const { playing, toggle, stop } = usePlayback(fail);

  const load = useCallback(async (query: string) => {
    const request = ++latest.current;
    try {
      const [first, total] = await Promise.all([listDictations(query), countDictations()]);
      if (request !== latest.current) return;
      setProblem(null);
      setCount(total);
      // The box for the search goes with the last entry.
      if (total === 0) setQuery("");
      setShown((before) => {
        const items = before?.query === query ? withFirstPage(first, before.items, DICTATION_PAGE) : first;
        const hasOlder = before && items.length > first.length ? before.hasOlder : first.length === DICTATION_PAGE;
        return { query, items, hasOlder };
      });
    } catch (e) {
      if (request === latest.current) setProblem(e);
    }
  }, []);

  const search = query.trim();
  // The first load is at once, each search 250 ms after the last key.
  const isLoaded = shown !== null;
  useEffect(() => {
    const timer = setTimeout(() => void load(search), isLoaded ? 250 : 0);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the end of the first load is no new search
  }, [search, load]);
  useDictationsChanged(() => void load(search));

  const loadOlder = async () => {
    if (!shown) return;
    const last = shown.items[shown.items.length - 1].id;
    try {
      const older = await listDictations(shown.query, last);
      setShown((now) => {
        // Another search came meanwhile, or the same entries by a second click.
        if (now?.query !== shown.query || now.items[now.items.length - 1]?.id !== last) return now;
        return { ...now, items: [...now.items, ...older], hasOlder: older.length === DICTATION_PAGE };
      });
    } catch (e) {
      fail(e);
    }
  };

  // The entries with a correction or a second transcript that is not finished.
  const [open, setOpen] = useState<Dictation[]>([]);
  const onOpen = useCallback(
    (dictation: Dictation, isOpen: boolean) =>
      setOpen((now) => {
        const others = now.filter((d) => d.id !== dictation.id);
        if (isOpen) return [...others, dictation];
        return others.length === now.length ? now : others;
      }),
    [],
  );
  const items = shown && withOpen(shown.items, open);

  // The button that stops the audio is on its entry.
  const isPlayingHidden = playing !== null && items !== null && !items.some((d) => d.id === playing);
  useEffect(() => {
    if (isPlayingHidden) stop();
  }, [isPlayingHidden, stop]);

  // The second transcripts that wait for other work.
  const [queued, setQueued] = useState<string[]>([]);
  useDictationAgainProgress(({ stage, recording_id: id }) =>
    setQueued((now) => {
      const others = now.filter((other) => other !== id);
      return stage === "queued" && id ? [...others, id] : others;
    }),
  );

  // In place of the guide, so that nothing below it is lost.
  // It comes together with the end of the settings, because behind them its field could not take the focus.
  const [showsTry, setShowsTry] = useState(justAllowed);
  const isFirstTry = ready && justAllowed && showsTry;
  useEffect(() => {
    if (justAllowed) setShowsSettings(false);
    setShowsTry(justAllowed);
  }, [justAllowed]);

  // The text spoken into the box is the first entry of the history. The box stays, or the text would
  // disappear in front of the user.
  const isEmpty = shown !== null && count === 0 && ready && !justAllowed;
  const [hasTryBox, setHasTryBox] = useState(false);
  useEffect(() => {
    if (isEmpty) setHasTryBox(true);
  }, [isEmpty]);

  // Rust keeps no history until the news about it was on this page.
  const [showsNews, setShowsNews] = useState(false);
  const isUntold = enabled && cfg?.dictation_history_told === false;
  useEffect(() => {
    if (!isUntold) return;
    setShowsNews(true);
    void save({ dictation_history_told: true });
    // `cfg`: if that failed, it is saved after the next change that works.
  }, [isUntold, cfg, save]);

  const setText = (id: string, text: string) =>
    setShown((s) => s && { ...s, items: s.items.map((d) => (d.id === id ? { ...d, text } : d)) });

  const keepHistory = async (keep: boolean) => {
    if ((await save({ dictation_history: keep })) && !keep && count > 0) setQuestion("off");
  };

  const confirmDelete = async () => {
    if (!question) return;
    setDeleting(true);
    try {
      if (typeof question === "string") {
        stop();
        await deleteAllDictations();
        setQuery("");
        setShown({ query: "", items: [], hasOlder: false });
        setOpen([]);
      } else {
        if (playing === question.id) stop();
        await deleteDictation(question.id);
        setShown((s) => s && { ...s, items: s.items.filter((d) => d.id !== question.id) });
        setOpen((now) => now.filter((d) => d.id !== question.id));
      }
      // Its text may still be in the box.
      setHasTryBox(false);
      toast(td.deleted, "success");
      setQuestion(null);
      await load(typeof question === "string" ? "" : search);
    } catch (e) {
      fail(e);
    } finally {
      setDeleting(false);
    }
  };

  if (!cfg) return null;
  const keys = keyOptions(cfg.dictation_shortcut, ts).find((o) => o.value === cfg.dictation_shortcut)!.label;
  const settings = (
    <DictationSettings
      dictation={dictation}
      onKeepHistory={(keep) => void keepHistory(keep)}
      onDeleteAll={count > 0 ? () => setQuestion("all") : undefined}
    />
  );
  return (
    <div className={cx("mx-auto w-full px-8 py-8", needsAccessByHand ? "max-w-[880px]" : "max-w-[720px]")}>
      <div className="flex min-h-8 items-center justify-between gap-4">
        <h1 className="text-[18px] font-bold text-ink">{ts.group}</h1>
        {(!needsSetup || needsAccessByHand) && (
          <Button size="sm" icon={<SettingsIcon size={14} />} onClick={() => setShowsSettings(true)}>{td.settings}</Button>
        )}
      </div>
      {ready && !isFirstTry && (
        <p className="mt-3 flex flex-wrap items-center gap-2 text-[13px] text-body">
          {td.hold.before}{" "}
          <kbd className="inline-flex h-7 min-w-9 items-center justify-center rounded-lg border border-b-2 border-border-3 bg-surface px-2 font-sans text-[13px] text-ink">
            {keys}
          </kbd>{" "}
          {td.hold.after}
        </p>
      )}
      {/* What is missing before dictation works belongs on the page, not behind a button. */}
      {isFirstTry && <TryDictation keys={keys} onDone={forgetJustAllowed} />}
      {needsAccessByHand ? <AccessSteps /> : needsSetup && !showsSettings && <div className="mt-5">{settings}</div>}

      {showsNews && (
        <div className="mt-5 flex items-center gap-4 rounded-card border border-brand/60 bg-brand/8 px-4 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-semibold text-ink">{td.notice}</div>
            <div className="mt-0.5 text-[12px] text-muted">{td.noticeDesc}</div>
            {/* The settings show it as well, where they are open. */}
            {error !== null && (needsAccessByHand || !needsSetup) && !showsSettings && (
              <p role="alert" className="mt-1 text-[12px] text-red">{translateError(error, t)}</p>
            )}
          </div>
          {!needsSetup && (
            <span className="flex items-center gap-2 text-[12px] text-body">
              <span aria-hidden="true">{ts.history}</span>
              <Toggle checked={cfg.dictation_history} onChange={(v) => void keepHistory(v)} label={ts.history} />
            </span>
          )}
          <IconButton label={t.common.close} onClick={() => setShowsNews(false)}>
            <XIcon size={16} />
          </IconButton>
        </div>
      )}

      {problem !== null && <p role="alert" className="mt-5 text-[13px] text-red">{translateError(problem, t)}</p>}

      {(isEmpty || hasTryBox) && ready && !isFirstTry && (
        <textarea
          aria-label={td.tryIt}
          placeholder={td.tryIt}
          className="mt-6 h-28 w-full resize-none rounded-card border border-border-3 bg-surface px-4 py-3.5 text-[14px] leading-[1.7] text-ink placeholder:text-faint"
        />
      )}

      {shown && items && count > 0 && (
        <>
          <label className="mt-5 flex items-center gap-2.5 rounded-ctl border border-border-3 bg-surface-2 px-3.5 py-2.5 text-dim">
            <SearchIcon size={15} />
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={td.search}
              aria-label={td.search}
              className="min-w-0 flex-1 bg-transparent text-[13px] text-ink outline-none placeholder:text-faint"
            />
          </label>
          {items.length === 0 && <p className="mt-6 text-[13px] text-muted">{td.noHits}</p>}
          {byDay(items, lang).map(({ day, items }) => (
            <section key={day}>
              <h2 className="mb-1 mt-6 text-[12px] font-medium text-muted">{day}</h2>
              <ul>
                {items.map((d) => (
                  <DictationRow
                    key={d.id}
                    dictation={d}
                    query={shown.query}
                    isPlaying={playing === d.id}
                    isQueued={queued.includes(d.id)}
                    onPlay={() => void toggle(d.id)}
                    onText={(text) => setText(d.id, text)}
                    onOpen={onOpen}
                    onDelete={() => setQuestion(d)}
                  />
                ))}
              </ul>
            </section>
          ))}
          {shown.hasOlder && (
            <Button size="sm" className="mt-4" onClick={() => void loadOlder()}>{td.older}</Button>
          )}
        </>
      )}

      {/* Escape closes the question first and the settings after it. */}
      <Drawer open={showsSettings} onClose={() => question === null && setShowsSettings(false)}>
        <div className="flex items-center justify-between border-b border-line px-5 py-4">
          <DialogTitle>{td.settingsTitle}</DialogTitle>
          <IconButton label={t.common.close} onClick={() => setShowsSettings(false)}><XIcon size={16} /></IconButton>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-5">{settings}</div>
      </Drawer>
      <ConfirmDialog
        open={question !== null}
        title={question === "all" ? ts.deleteAllTitle : question === "off" ? ts.deleteOldTitle : td.deleteTitle}
        body={typeof question === "string" ? ts.deleteAllBody(count) : td.deleteBody}
        confirmLabel={ts.deleteAllConfirm}
        cancelLabel={question === "off" ? ts.keepOld : undefined}
        busy={deleting}
        onConfirm={() => void confirmDelete()}
        onCancel={() => setQuestion(null)}
      />
    </div>
  );
}
