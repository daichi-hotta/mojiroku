// Dictionary terms in AI model settings.
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { translateError, useI18n } from "@/i18n";
import { editorKey } from "@/components/composite";
import { changeTerms, getSettings } from "@/lib/tauri";
import { effectiveTranscribeLanguage, type Settings } from "@/lib/types";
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

/** As in Rust (MAX_TERMS in settings.rs). */
const MAX_TERMS = 100;

/** The terms on the screen, which no file has, with those that a backup brought. Null when they are too many together. */
export const withRestored = (shown: string[], restored: string[]): string[] | null => {
  const both = [...new Set([...shown, ...restored])];
  return both.length > MAX_TERMS ? null : both;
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
  const [error, setError] = useState<unknown>(null);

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
        // Settings that cannot be read come as an empty list, and a backup never removes a term.
        void getSettings().then((s) => {
          if (s.dictionary.length === 0) return;
          setSaved(s);
          const both = unread.current ? withRestored(confirmed.current, s.dictionary) : s.dictionary;
          // Too many: what is saved wins, or every later change would be refused.
          if (both === null) (unread.current = false), setError("error.settings.dictionary_too_long");
          confirmed.current = both ?? s.dictionary;
          merge(confirmed.current);
        }, setError);
      }),
    [],
  );
  // Refresh on opening because sections stay mounted.
  useEffect(() => {
    if (visible) getSettings().then((s) => setSaved((cur) => cur && s), () => {});
  }, [visible]);

  // One after the other: after unread settings a change is compared with what the one before it saved.
  const last = useRef<Promise<unknown>>(Promise.resolve());
  const save = (next: Row[]): Promise<boolean> => {
    setRows(next);
    setError(null);
    const saving = last.current.then(() => send(terms, next.map((r) => r.term)));
    last.current = saving;
    return saving;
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
      if (dictionary.join("\n") !== after.join("\n")) merge(dictionary);
      return true;
    } catch (e) {
      setError(e);
      if (String(e).startsWith("error.settings.read_failed")) unread.current = true;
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
  const alert = error !== null && <p role="alert" className="mt-2 ml-0.5 text-[12px] text-red">{translateError(error, t)}</p>;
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
                onBlur={(e) => edit(i, e.currentTarget)}
                onKeyDown={(e) => {
                  const k = key(e);
                  if (k) e.preventDefault();
                  if (k === "save") e.currentTarget.blur();
                  else if (k === "cancel") e.currentTarget.value = term;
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
