// Dictionary terms in AI model settings.
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { translateError, useI18n } from "@/i18n";
import { editorKey } from "@/components/composite";
import { changeTerms, getSettings } from "@/lib/tauri";
import { effectiveTranscribeLanguage, type Settings } from "@/lib/types";
import { useUnsavedText } from "@/lib/unsavedText";
import { Button } from "@/components/ui";
import { onRestored } from "@/features/backup/backupWork";
import { GroupLabel, SettingsCard } from "../SettingsView";

const FIELD =
  "min-w-0 flex-1 rounded-ctl border border-border-2 bg-surface-2 px-3 py-1.5 text-[13px] text-body focus:border-brand focus:outline-none";

/**
 * Whisper takes at most 223 tokens of terms from the top of the list, and a token is at least one
 * byte. So a list whose terms and separators are over 223 UTF-8 bytes may lose its last terms
 * (`select_term_tokens` in mojiroku-core).
 */
export const termsMayBeCut = (terms: string[], language: "ja" | "en") => {
  const separator = language === "ja" ? "、" : ", ";
  return new TextEncoder().encode(terms.join(separator)).length > 223;
};

const cannotRead = (e: unknown) => String(e).startsWith("error.settings.read_failed");

/** As in Rust (MAX_TERMS in settings.rs). */
const MAX_TERMS = 100;

/**
 * The terms on the screen, which no file has, with those that a backup brought behind them. The latter are saved
 * already, so when there are too many, the last ones that only the screen has are `left`.
 */
export const withRestored = (shown: string[], restored: string[]): { terms: string[]; left: string[] } => {
  const own = shown.filter((term) => !restored.includes(term));
  const left = own.slice(Math.max(0, MAX_TERMS - restored.length));
  const kept = shown.filter((term) => !left.includes(term));
  return { terms: [...kept, ...restored.filter((term) => !shown.includes(term))], left };
};

const key = (e: KeyboardEvent) => editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });

type Row = { id: number; term: string };

export function Terms({ visible }: { visible: boolean }) {
  const { t } = useI18n();
  const tt = t.settings.models.terms;
  const [saved, setSaved] = useState<Settings | null>(null);
  // Keep row keys stable while editing.
  const nextId = useRef(0);
  const [rows, setRows] = useState<Row[]>([]);
  const terms = rows.map((r) => r.term);
  const fresh = (list: string[]) => setRows(list.map((term) => ({ id: nextId.current++, term })));
  // The list that the app has confirmed last. A refused change goes back to it.
  const confirmed = useRef<string[]>([]);
  // The settings could not be read. Whatever replaces them does not have the terms on the screen.
  const unread = useRef(false);
  const [draft, setDraft] = useState("");
  // The row whose field differs from its term. It is saved when the field is left.
  const [changed, setChanged] = useState<number | null>(null);
  useUnsavedText(draft.trim() !== "" || rows.some((r) => r.id === changed));
  const [error, setError] = useState<unknown>(null);
  // Terms that had no room beside those of a backup.
  const [left, setLeft] = useState<string[]>([]);

  useEffect(() => {
    getSettings().then((s) => (setSaved(s), fresh((confirmed.current = s.dictionary))), setError);
  }, []);
  // The list as it was saved, also with terms that came from a backup.
  // A row that stays keeps its field, in which the user may be typing.
  const merge = (list: string[]) =>
    setRows((cur) => {
      const left = [...cur];
      return list.map((term) => {
        const i = left.findIndex((r) => r.term === term);
        return i < 0 ? { id: nextId.current++, term } : left.splice(i, 1)[0];
      });
    });
  useEffect(
    () =>
      onRestored(() => {
        void inTurn(async () => {
          const s = await getSettings();
          // Settings that cannot be read come as an empty list, and a backup never removes a term.
          if (s.dictionary.length === 0) return;
          setSaved(s);
          if (unread.current) {
            const { terms, left } = withRestored(confirmed.current, s.dictionary);
            if (await send(s.dictionary, terms)) setLeft((cur) => [...new Set([...cur, ...left])]);
            return;
          }
          confirmed.current = s.dictionary;
          setLeft((cur) => cur.filter((term) => !s.dictionary.includes(term)));
          if (waiting.current === 0) merge(s.dictionary);
        }).catch(setError);
      }),
    [],
  );
  // Refresh on opening because sections stay mounted.
  useEffect(() => {
    if (visible) getSettings().then((s) => setSaved((cur) => cur && s), () => {});
  }, [visible]);

  // One after the other: after unread settings a change is compared with what the one before it saved.
  const last = useRef<Promise<unknown>>(Promise.resolve());
  const waiting = useRef(0);
  const inTurn = <T,>(work: () => Promise<T>): Promise<T> => {
    waiting.current++;
    const done = last.current.then(() => {
      waiting.current--;
      return work();
    });
    last.current = done.catch(() => {});
    return done;
  };
  const save = (next: Row[]): Promise<boolean> => {
    setRows(next);
    setError(null);
    return inTurn(() => send(terms, next.map((r) => r.term)));
  };
  const send = async (before: string[], after: string[]) => {
    try {
      let to = after;
      if (unread.current) {
        // The terms on the screen count. Saved ones that were never on it, as from a backup, stay.
        const now = (await getSettings()).dictionary;
        const known = new Set([...confirmed.current, ...before, ...after]);
        before = now;
        to = [...after, ...now.filter((term) => !known.has(term))];
      }
      const dictionary = await changeTerms(before, to);
      unread.current = false;
      confirmed.current = dictionary;
      setSaved((cur) => cur && { ...cur, dictionary });
      // Those that the user has added again.
      setLeft((cur) => cur.filter((term) => !dictionary.includes(term)));
      // A refusal just before may have put other rows there. With a further change on its way, the rows are those of it.
      if (waiting.current === 0) merge(dictionary);
      setError((cur: unknown) => (cannotRead(cur) ? null : cur));
      return true;
    } catch (e) {
      setError(e);
      if (cannotRead(e)) unread.current = true;
      // Nothing was changed. New rows, so that the fields show it.
      fresh(confirmed.current);
      return false;
    }
  };

  // Skip blank and duplicate terms.
  const usable = (term: string, except?: number) => !!term && !terms.some((x, i) => x === term && i !== except);
  // Clear input only on successful save.
  const add = () => {
    const term = draft.trim();
    if (!usable(term)) return;
    void save([...rows, { id: nextId.current++, term }]).then((ok) => ok && setDraft((d) => (d.trim() === term ? "" : d)));
  };
  // Revert empty or duplicate edits.
  const edit = (i: number, box: HTMLInputElement) => {
    const term = box.value.trim();
    if (term !== terms[i] && usable(term, i)) void save(rows.map((r, j) => (j === i ? { ...r, term } : r)));
    else box.value = terms[i];
  };

  if (!saved && !error) return null;
  const alert = (error !== null || left.length > 0) && (
    <div role="alert" className="mt-2 ml-0.5 text-[12px] text-red">
      {error !== null && <p>{translateError(error, t)}</p>}
      {left.length > 0 && (
        <p>
          {tt.left(left)}{" "}
          <button type="button" className="underline" onClick={() => setLeft([])}>
            {t.common.close}
          </button>
        </p>
      )}
    </div>
  );
  // Prevent edits after a failed load to avoid overwriting unseen terms.
  if (!saved)
    return (
      <>
        <GroupLabel>{tt.group}</GroupLabel>
        {alert}
      </>
    );
  return (
    <>
      <GroupLabel>{tt.group}</GroupLabel>
      <p className="mb-2 ml-0.5 text-[12px] text-muted">{tt.note}</p>
      <SettingsCard>
        <ul aria-label={tt.group}>
          {rows.map(({ id, term }, i) => (
            <li key={id} className="flex items-center gap-2 border-b border-border px-4 py-2">
              <input
                defaultValue={term}
                maxLength={50}
                aria-label={tt.edit(term)}
                className={FIELD}
                onChange={(e) => setChanged(e.currentTarget.value === term ? null : id)}
                onBlur={(e) => {
                  edit(i, e.currentTarget);
                  setChanged(null);
                }}
                onKeyDown={(e) => {
                  const k = key(e);
                  if (k) e.preventDefault();
                  if (k === "save") e.currentTarget.blur();
                  else if (k === "cancel") {
                    e.currentTarget.value = term;
                    setChanged(null);
                  }
                }}
              />
              <Button size="sm" variant="danger" aria-label={`${t.common.delete} ${term}`}
                // Preserve focus during editing.
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => void save(rows.filter((r) => r.id !== id))}
              >
                {t.common.delete}
              </Button>
            </li>
          ))}
        </ul>
        <div className="flex items-center gap-2 px-4 py-2.5">
          <input
            value={draft}
            maxLength={50}
            aria-label={tt.newTerm}
            placeholder={tt.newTerm}
            className={FIELD}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (key(e) === "save") (e.preventDefault(), add());
            }}
          />
          <Button size="sm" disabled={!usable(draft.trim())} onClick={add}>
            {tt.add}
          </Button>
        </div>
      </SettingsCard>
      {alert}
      {termsMayBeCut(terms, effectiveTranscribeLanguage(saved)) && (
        <p className="mt-2 ml-0.5 text-[12px] text-muted">{tt.long}</p>
      )}
      <p className="mt-2 ml-0.5 text-[12px] text-muted">{tt.applies}</p>
    </>
  );
}
