// 設定 › AI モデルの「用語」（Issue #331）。文字起こしで正しく書いてほしい語を追加・編集・削除する。
// 保存先は settings.json の dictionary。Rust が保存時に整え、ジョブは積んだ時点の一覧を使う（ADR-0059）。
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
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

type Row = { id: number; term: string };

export function Terms({ visible }: { visible: boolean }) {
  const { t } = useI18n();
  const tt = t.settings.models.terms;
  const [saved, setSaved] = useState<Settings | null>(null);
  // 行の key は語が変わっても変えない（編集中に Delete を押しても、行が作り直されてクリックが消えないように）。
  const nextId = useRef(0);
  const [rows, setRows] = useState<Row[]>([]);
  const terms = rows.map((r) => r.term);
  const fresh = (list: string[]) => setRows(list.map((term) => ({ id: nextId.current++, term })));
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    getSettings().then((s) => (setSaved(s), fresh(s.dictionary)), setError);
  }, []);
  // 区分は隠れても外れないので、開くたびに読み直す（一般で変えた文字起こしの言語で注記の区切りを数える）。
  useEffect(() => {
    if (visible) getSettings().then((s) => setSaved((cur) => cur && s), () => {});
  }, [visible]);

  // 保存直前に読み直して dictionary だけ差し替える（他の設定を古い値で巻き戻さない）。
  // 失敗したら、保存されている一覧に戻す。
  const save = async (next: Row[]) => {
    setRows(next);
    setError(null);
    const dictionary = next.map((r) => r.term);
    let cur: Settings | null = null;
    try {
      cur = await getSettings();
      await setSettings({ ...cur, dictionary });
      setSaved({ ...cur, dictionary });
      return true;
    } catch (e) {
      setError(e);
      fresh(cur?.dictionary ?? saved?.dictionary ?? []);
      return false;
    }
  };

  // 空の語と、すでにある語は足さない。
  const usable = (term: string, except?: number) => !!term && !terms.some((x, i) => x === term && i !== except);
  // 欄は保存できたときだけ空にする（断られた語を打ち直さなくて済むように）。
  const add = () => {
    const term = draft.trim();
    if (!usable(term)) return;
    void save([...rows, { id: nextId.current++, term }]).then((ok) => ok && setDraft((d) => (d.trim() === term ? "" : d)));
  };
  // 空にした語・ほかと重なった語は、元の語に戻す。
  const edit = (i: number, box: HTMLInputElement) => {
    const term = box.value.trim();
    if (term !== terms[i] && usable(term, i)) void save(rows.map((r, j) => (j === i ? { ...r, term } : r)));
    else box.value = terms[i];
  };

  if (!saved && !error) return null;
  const alert = error !== null && <p role="alert" className="mt-2 ml-0.5 text-[12px] text-red">{translateError(error, t)}</p>;
  // 読めなかった一覧に語を足すと、誰も見ていない一覧を置き換えてしまうので、欄は出さない。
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
                // 編集中の欄を blur させない（編集を保存せずに、その行を消す）。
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
