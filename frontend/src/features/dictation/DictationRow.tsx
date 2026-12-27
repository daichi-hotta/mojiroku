// One entry of the dictation history (ADR-0072).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { translateError, useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { cx } from "@/lib/cx";
import { copyText } from "@/lib/share";
import { cancelDictationAgain, correctDictation, getSettings, setSettings, transcribeDictationAgain } from "@/lib/tauri";
import { effectiveTranscribeLanguage, formatClock, type Dictation } from "@/lib/types";
import { editorKey, markMatches } from "@/components/composite";
import { CopyIcon, PauseIcon, PencilIcon, PlusIcon, RefreshIcon, SpeakerIcon, TrashIcon, XIcon } from "@/components/icons";
import { Button, IconButton, MoreMenu, Spinner } from "@/components/ui";
import { termsMayBeCut } from "@/features/settings/components/Terms";
import { markNewWords, newTerms } from "./dictations";

const ACTION = "h-7 w-7 text-dim";

export function DictationRow({
  dictation,
  query,
  isPlaying,
  isQueued,
  onPlay,
  onText,
  onOpen,
  onDelete,
}: {
  dictation: Dictation;
  query: string;
  isPlaying: boolean;
  /** The second transcript waits for other work. */
  isQueued: boolean;
  /** Plays the audio, or stops it while it plays. */
  onPlay: () => void;
  /** The entry has another text now. */
  onText: (text: string) => void;
  /** Whether a correction, a second transcript or an offer of terms is open, which a search must not take away. */
  onOpen: (dictation: Dictation, isOpen: boolean) => void;
  onDelete: () => void;
}) {
  const { t } = useI18n();
  const { toast } = useApp();
  const td = t.dictation;
  const { id, text } = dictation;
  const [draft, setDraft] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // The second transcript: null until it is asked for, then "running" until its text is there.
  const [again, setAgain] = useState<"running" | { text: string } | null>(null);
  // Words of the last correction by hand that are not registered as terms yet.
  const [terms, setTerms] = useState<string[]>([]);
  const isOpen = draft !== null || again !== null || terms.length > 0;
  useEffect(() => onOpen(dictation, isOpen), [onOpen, dictation, isOpen]);
  const second = again !== null && again !== "running" ? again.text : null;
  const pieces = useMemo(() => (second === null ? [] : markNewWords(text, second)), [text, second]);

  const copy = () =>
    void copyText(text).then(
      () => toast(td.copied, "success"),
      (e) => toast(translateError(e, t), "error"),
    );

  const correct = async (next: string) => {
    if (!(await replaceText(next)) || next === text) return;
    // Without the settings there is only no offer.
    const known = await getSettings().then((s) => s.dictionary, () => null);
    setTerms(known ? newTerms(text, next, known) : []);
  };

  const addTerm = async (term: string) => {
    if (saving) return;
    setSaving(true);
    try {
      const settings = await getSettings();
      const dictionary = [...new Set([...settings.dictionary, term])];
      if (dictionary.length > settings.dictionary.length) await setSettings({ ...settings, dictionary });
      setTerms((now) => now.filter((other) => other !== term));
      if (termsMayBeCut(dictionary, effectiveTranscribeLanguage(settings))) toast(td.termAddedLong(term));
      else toast(td.termAdded(term), "success");
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setSaving(false);
    }
  };

  /** Whether the entry has this text now. */
  const replaceText = async (next: string): Promise<boolean> => {
    if (!next || saving) return false;
    setSaving(true);
    try {
      if (next !== text) {
        await correctDictation(id, next);
        onText(next);
        setTerms([]);
      }
      setDraft(null);
      setAgain(null);
      return true;
    } catch (e) {
      toast(translateError(e, t), "error");
      return false;
    } finally {
      setSaving(false);
    }
  };

  // The run whose text is still wanted. Whisper stops with it, or it would keep a new dictation waiting.
  const run = useRef<object | null>(null);
  const cancelRun = useCallback(() => {
    if (run.current) cancelDictationAgain(id).catch(() => {});
    run.current = null;
  }, [id]);
  useEffect(() => cancelRun, [cancelRun]);

  const transcribeAgain = async () => {
    const mine = {};
    run.current = mine;
    setAgain("running");
    let next = "";
    let error: unknown = null;
    try {
      next = await transcribeDictationAgain(id);
    } catch (e) {
      error = e;
    }
    if (run.current !== mine) return;
    run.current = null;
    if (error === null && next && next !== text) return setAgain({ text: next });
    setAgain(null);
    if (error !== null) toast(translateError(error, t), "error");
    else if (next) toast(td.againSame, "success");
    else toast(td.againEmpty);
  };

  return (
    <li
      // The background is wider than the row, so that the lines between the rows keep the width of the page.
      // No z-index here: the menu of a row has to lie above the rows below it.
      className={cx(
        "group relative flex gap-4 border-b border-line py-3",
        "before:absolute before:-inset-x-3 before:inset-y-0 before:rounded-ctl",
        "hover:before:bg-hover/60 focus-within:before:bg-hover/60",
      )}
    >
      <time dateTime={dictation.created_at} className="relative w-11 shrink-0 pt-0.5 font-mono text-[12px] text-dim tnum">
        {formatClock(dictation.created_at)}
      </time>
      <div className="relative min-w-0 flex-1">
        {draft === null ? (
          <p className="whitespace-pre-wrap break-words text-[14px] leading-[1.7] text-speech">{markMatches(text, query)}</p>
        ) : (
          <div className="flex flex-col gap-2">
            <textarea
              autoFocus
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                const key = editorKey({ key: e.key, isComposing: e.nativeEvent.isComposing, keyCode: e.keyCode });
                if (key) e.preventDefault();
                if (key === "cancel" && !saving) setDraft(null);
                if (key === "save") void correct(draft.trim());
              }}
              aria-label={td.editLabel}
              rows={3}
              className="w-full resize-y rounded-ctl border border-border-2 bg-surface-2 px-2 py-1 text-[14px] leading-[1.7] text-ink"
            />
            <div className="flex gap-2">
              <Button size="sm" variant="primary" disabled={!draft.trim() || saving} onClick={() => void correct(draft.trim())}>
                {t.common.save}
              </Button>
              <Button size="sm" variant="ghost" disabled={saving} onClick={() => setDraft(null)}>
                {t.common.cancel}
              </Button>
            </div>
          </div>
        )}
        {(dictation.app || !dictation.is_typed) && (
          <div className="mt-1 flex items-center gap-2 text-[12px] text-muted">
            {dictation.app && markMatches(dictation.app, query)}
            {!dictation.is_typed && (
              <span className="rounded-tag bg-amber/15 px-1.5 py-0.5 text-[11px] text-amber">{td.notTyped}</span>
            )}
          </div>
        )}
        {!dictation.is_typed && draft === null && (
          <Button size="sm" className="mt-2.5" icon={<CopyIcon size={14} />} onClick={copy}>
            {td.copy}
          </Button>
        )}
        {terms.length > 0 && draft === null && (
          <div role="group" aria-label={td.termsHint} className="mt-2">
            <div className="flex items-center gap-1 text-[12px] text-muted">
              {td.termsHint}
              <IconButton label={t.common.close} className={ACTION} onClick={() => setTerms([])}><XIcon size={14} /></IconButton>
            </div>
            <div className="mt-1 flex flex-wrap gap-2">
              {terms.map((term) => (
                <Button
                  key={term}
                  size="sm"
                  icon={<PlusIcon size={14} />}
                  disabled={saving}
                  aria-label={td.addTerm(term)}
                  onClick={() => void addTerm(term)}
                >
                  {term}
                </Button>
              ))}
            </div>
          </div>
        )}
        {again === "running" && (
          <div className="mt-3 flex items-center gap-2 text-[12px] text-muted">
            <Spinner size={13} />
            <span role="status">{isQueued ? t.job.queued : td.againRunning}</span>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                cancelRun();
                setAgain(null);
              }}
            >
              {t.job.cancel}
            </Button>
          </div>
        )}
        {second !== null && (
          <div className="mt-3 rounded-card border border-border-3 bg-surface p-3.5">
            <div className="text-[12px] font-medium text-muted">{td.againTitle}</div>
            <p className="mt-1.5 whitespace-pre-wrap break-words text-[14px] leading-[1.7] text-speech">
              {pieces.map((piece, i) =>
                piece.isNew ? (
                  <mark key={i} className="rounded bg-brand/16 text-ink">{piece.text}</mark>
                ) : (
                  piece.text
                ),
              )}
            </p>
            <div className="mt-3 flex gap-2">
              <Button size="sm" variant="primary" disabled={saving} onClick={() => void replaceText(second)}>
                {td.useAgain}
              </Button>
              <Button size="sm" disabled={saving} onClick={() => setAgain(null)}>{td.keep}</Button>
            </div>
          </div>
        )}
      </div>
      <div
        className={cx(
          "relative flex w-[120px] shrink-0 items-start justify-end gap-0.5 transition-opacity",
          "group-focus-within:opacity-100 group-hover:opacity-100 has-[[aria-expanded=true]]:opacity-100",
          !isPlaying && "opacity-0",
        )}
      >
        {draft === null && (
          <>
            {/* The second transcript is compared with the text as it is. */}
            <IconButton label={td.edit} className={ACTION} disabled={again !== null} onClick={() => setDraft(text)}>
              <PencilIcon size={15} />
            </IconButton>
            <IconButton label={td.copy} className={ACTION} onClick={copy}><CopyIcon size={15} /></IconButton>
          </>
        )}
        {/* Also beside a correction, which often needs a second listen. */}
        {dictation.has_audio && (
          <IconButton label={isPlaying ? td.stop : td.play} className={ACTION} onClick={onPlay}>
            {isPlaying ? <PauseIcon size={15} /> : <SpeakerIcon size={15} />}
          </IconButton>
        )}
        {draft === null && (
          <MoreMenu
            width={230}
            items={[
              ...(dictation.has_audio
                ? [{
                    label: td.again,
                    icon: <RefreshIcon size={14} />,
                    disabled: again !== null,
                    onSelect: () => void transcribeAgain(),
                  }]
                : []),
              { label: t.common.delete, icon: <TrashIcon size={14} />, danger: true, onSelect: onDelete },
            ]}
          />
        )}
      </div>
    </li>
  );
}
