// The user's own note to a recording (Issue #644), saved while they write.
import { useCallback, useEffect, useRef, useState } from "react";
import { useApp } from "@/lib/app";
import { MAX_NOTE_CHARS, noteIsSaved, readNote, saveNote, writeNote } from "@/lib/notes";
import { translateError, useI18n } from "@/i18n";

const SAVE_AFTER_MS = 600;

export function NoteTab({ recordingId }: { recordingId: string }) {
  const { toast } = useApp();
  const { t } = useI18n();
  // Null until read. A note that cannot be read shows no field, so that nothing replaces it.
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [state, setState] = useState<"unchanged" | "writing" | "saved">("unchanged");
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const mounted = useRef(true);
  // For a save that fails after the user left. The text is still here when they come back.
  const failed = useRef((_: unknown) => {});
  failed.current = (e) => toast(`${t.note.notSaved}: ${translateError(e, t)}`, "error");

  const save = useCallback(async () => {
    clearTimeout(timer.current);
    if (noteIsSaved(recordingId)) return;
    try {
      await saveNote(recordingId);
      if (!mounted.current) return;
      setError(null);
      if (noteIsSaved(recordingId)) setState("saved");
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
          <textarea
            aria-label={t.note.label}
            placeholder={t.note.placeholder}
            value={text}
            maxLength={MAX_NOTE_CHARS}
            onChange={(e) => {
              setText(e.target.value);
              setState("writing");
              writeNote(recordingId, e.target.value);
              clearTimeout(timer.current);
              timer.current = setTimeout(() => void save(), SAVE_AFTER_MS);
            }}
            onBlur={() => void save()}
            className="block h-[52vh] min-h-40 w-full resize-y rounded-card border border-border-3 bg-surface px-5 py-4 text-[15px] leading-7 text-ink placeholder:text-faint"
          />
          <p role="status" className="mt-2 min-h-4 text-[12px] text-muted">
            {text.length >= MAX_NOTE_CHARS ? t.note.full : error === null && state === "saved" ? t.note.saved : ""}
          </p>
        </>
      )}
    </div>
  );
}
