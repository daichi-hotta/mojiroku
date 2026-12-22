// 設定 › AI モデルの「用語」（Issue #331）。文字起こしで正しく書いてほしい語を追加・編集・削除する。
// 保存先は settings.json の dictionary。Rust が保存時に整え、ジョブは積んだ時点の一覧を使う（ADR-0059）。
import { useEffect, useState, type KeyboardEvent } from "react";
import { translateError, useI18n } from "@/i18n";
import { editorKey } from "@/components/composite";
import { getSettings, setSettings } from "@/lib/tauri";
import { effectiveTranscribeLanguage, type Settings } from "@/lib/types";
import { Button } from "@/components/ui";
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

const key = (e: KeyboardEvent) => editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });

export function Terms() {
  const { t } = useI18n();
  const tt = t.settings.models.terms;
  const [saved, setSaved] = useState<Settings | null>(null);
  const [terms, setTerms] = useState<string[]>([]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    getSettings().then((s) => (setSaved(s), setTerms(s.dictionary)), setError);
  }, []);

  // 保存直前に読み直して dictionary だけ差し替える（他の設定を古い値で巻き戻さない）。
  // 失敗したら、保存されている一覧に戻す。
  const save = async (next: string[]) => {
    setTerms(next);
    setError(null);
    let cur: Settings | null = null;
    try {
      cur = await getSettings();
      await setSettings({ ...cur, dictionary: next });
      setSaved({ ...cur, dictionary: next });
    } catch (e) {
      setError(e);
      setTerms(cur?.dictionary ?? saved?.dictionary ?? []);
    }
  };

  // 空の語と、すでにある語は足さない。
  const usable = (term: string, except?: number) => !!term && !terms.some((x, i) => x === term && i !== except);
  const add = () => {
    const term = draft.trim();
    if (!usable(term)) return;
    setDraft("");
    void save([...terms, term]);
  };
  // 空にした語・ほかと重なった語は、元の語に戻す。
  const edit = (i: number, box: HTMLInputElement) => {
    const term = box.value.trim();
    if (term !== terms[i] && usable(term, i)) void save(terms.map((x, j) => (j === i ? term : x)));
    else box.value = terms[i];
  };

  if (!saved && !error) return null;
  return (
    <>
      <GroupLabel>{tt.group}</GroupLabel>
      <p className="mb-2 ml-0.5 text-[12px] text-muted">{tt.note}</p>
      <SettingsCard>
        <ul aria-label={tt.group}>
          {terms.map((term, i) => (
            <li key={`${i}:${term}`} className="flex items-center gap-2 border-b border-border px-4 py-2">
              <input
                defaultValue={term}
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
              <Button size="sm" variant="danger" aria-label={`${t.common.delete} ${term}`} onClick={() => void save(terms.filter((_, j) => j !== i))}>
                {t.common.delete}
              </Button>
            </li>
          ))}
        </ul>
        <div className="flex items-center gap-2 px-4 py-2.5">
          <input
            value={draft}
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
      {error !== null && <p role="alert" className="mt-2 ml-0.5 text-[12px] text-red">{translateError(error, t)}</p>}
      {saved && termsMayBeCut(terms, effectiveTranscribeLanguage(saved)) && (
        <p className="mt-2 ml-0.5 text-[12px] text-muted">{tt.long}</p>
      )}
      <p className="mt-2 ml-0.5 text-[12px] text-muted">{tt.applies}</p>
    </>
  );
}
