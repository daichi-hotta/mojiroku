// The user's own note to a recording (Issue #644), saved while they write.
import { useCallback, useEffect, useRef, useState } from "react";
import { useApp } from "@/lib/app";
import { MAX_NOTE_CHARS, noteIsSaved, readNote, saveNote, writeNote } from "@/lib/notes";
import { noteTimes } from "@/lib/noteTimes";
import { translateError, useI18n } from "@/i18n";
import { AddTimeButton, markCursor } from "@/components/AddTimeButton";
import { PlayIcon } from "@/components/icons";

export function NoteTab({ recordingId, playMs, onSeek }: {
  recordingId: string;
  /** Where the player is, or null before anything was played. */
  playMs: number | null;
  /** Plays from a moment. Undefined without audio there. */
  onSeek: (ms: number) => (() => void) | undefined;
}) {
  const { toast } = useApp();
  const { t } = useI18n();
  // Null until read. A note that cannot be read shows no field, so that nothing replaces it.
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [saved, setSaved] = useState(false);
  const mounted = useRef(true);
  const field = useRef<HTMLTextAreaElement | null>(null);
  // For a save that fails after the user left. The text is still here when they come back.
  const failed = useRef((_: unknown) => {});
  failed.current = (e) => toast(`${t.note.notSaved}: ${translateError(e, t)}`, "error");

  const save = useCallback(async () => {
    if (noteIsSaved(recordingId)) return;
    try {
      await saveNote(recordingId);
      if (!mounted.current) return;
      setError(null);
      setSaved(true);
    } catch (e) {
      if (mounted.current) setError(e);
      else failed.current(e);
    }
  }, [recordingId]);

  const read = useCallback(() => {
    readNote(recordingId).then(
      (note) => {
        if (!mounted.current) return;
        setError(null);
        setText(note);
        void save();
      },
      (e) => mounted.current && setError(e),
    );
  }, [recordingId, save]);

  useEffect(() => {
    mounted.current = true;
    read();
    return () => {
      mounted.current = false;
      void save();
    };
  }, [read, save]);

  const times = noteTimes(text ?? "").flatMap((moment) => {
    const play = onSeek(moment.ms);
    return play ? [{ ...moment, play }] : [];
  });

  return (
    <div>
      {error !== null && (
        <div role="alert" className="mb-4 flex items-center justify-between gap-3 rounded-card border border-red/40 bg-red/8 px-4 py-3">
          <span className="text-[13px] text-red-light">
            {text === null ? t.note.readFailed : t.note.notSaved}: {translateError(error, t)}
          </span>
          <button
            type="button"
            onClick={() => (text === null ? read() : void save())}
            className="h-8 shrink-0 rounded-ctl border border-red/40 px-3 text-[12px] font-medium text-red-light transition-colors hover:bg-red/12"
          >
            {t.common.retry}
          </button>
        </div>
      )}
      {text !== null && (
        <>
          {times.length > 0 && (
            <ul aria-label={t.note.times} className="mb-3 flex flex-wrap gap-1.5">
              {times.map((moment, i) => (
                <li key={i} className="min-w-0 max-w-full">
                  <button
                    type="button"
                    data-seek
                    onClick={moment.play}
                    title={moment.text || t.composite.playFromHere}
                    aria-label={`${t.composite.playFromHere} ${moment.time} ${moment.text}`.trim()}
                    className="flex h-7 max-w-64 items-center gap-1.5 rounded-ctl border border-border-3 px-2.5 text-[12px] text-sub transition-colors hover:bg-hover hover:text-ink"
                  >
                    <PlayIcon size={11} className="shrink-0" />
                    <span className="shrink-0 font-mono text-[11px] tnum">{moment.time}</span>
                    {moment.text && <span className="truncate">{moment.text}</span>}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <textarea
            ref={field}
            onFocus={markCursor}
            aria-label={t.note.label}
            placeholder={t.note.placeholder}
            value={text}
            maxLength={MAX_NOTE_CHARS}
            onChange={(e) => {
              setText(e.target.value);
              // At once, because the app can quit at any time. While one save runs, the next takes the last text.
              writeNote(recordingId, e.target.value);
              void save();
            }}
            className="block h-[52vh] min-h-40 w-full resize-y rounded-card border border-border-3 bg-surface px-5 py-4 text-[15px] leading-7 text-ink placeholder:text-faint"
          />
          <div className="mt-2 flex min-h-7 items-center gap-3">
            {playMs !== null && <AddTimeButton field={field} now={() => playMs} />}
            <p role="status" className="text-[12px] text-muted">
              {text.length >= MAX_NOTE_CHARS ? t.note.full : error === null && saved ? t.note.saved : ""}
            </p>
          </div>
        </>
      )}
    </div>
  );
}
