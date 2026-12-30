// The participants of a recording in the details header, editable after the meeting (Issue #512).
import { useEffect, useRef, useState } from "react";
import { getParticipants, setParticipants } from "@/lib/tauri";
import { useApp } from "@/lib/app";
import { NO_PARTICIPANTS, finishParticipants, type ParticipantList } from "@/lib/participants";
import { translateError, useI18n } from "@/i18n";
import { ParticipantsField } from "@/components/ParticipantsField";
import { UsersIcon } from "@/components/icons";

const same = (a: string[], b: string[]) => a.length === b.length && a.every((n, i) => n === b[i]);

export function ParticipantsButton({
  recordingId,
  locked = false,
  onOpen,
}: {
  recordingId: string;
  locked?: boolean;
  /** The field for names opened or closed. Keeps its identity. */
  onOpen?: (open: boolean) => void;
}) {
  const { toast } = useApp();
  const { t } = useI18n();
  // Null until read. A list that cannot be read hides the button, so that no save replaces it.
  const [list, setList] = useState<ParticipantList | null>(null);
  const [open, setOpen] = useState(false);
  const listRef = useRef(list);
  listRef.current = list;
  const saved = useRef<string[]>([]);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const latest = useRef(0);
  const boxRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let current = true;
    getParticipants(recordingId)
      .then((names) => {
        if (!current) return;
        saved.current = names;
        setList({ ...NO_PARTICIPANTS, names });
      })
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, [recordingId]);

  // One save after the other, so the last change wins.
  const save = (names: string[]) => {
    const request = ++latest.current;
    queue.current = queue.current.then(() =>
      setParticipants(recordingId, names).then(
        (cleaned) => {
          saved.current = cleaned;
          if (request === latest.current) setList((cur) => cur && { ...cur, names: cleaned });
        },
        (e) => {
          toast(translateError(e, t), "error");
          if (request === latest.current) setList((cur) => cur && { ...cur, names: saved.current, problem: null });
        },
      ),
    );
  };

  const change = (next: ParticipantList) => {
    const before = listRef.current;
    setList(next);
    if (!before || !same(before.names, next.names)) save(next.names);
  };

  const close = () => {
    setOpen(false);
    const cur = listRef.current;
    if (!cur) return;
    const { names, refused } = finishParticipants(cur);
    if (refused) toast(t.participants.notSaved(refused), "error");
    setList({ ...cur, names, draft: "", problem: null });
    if (!same(cur.names, names)) save(names);
  };
  const closeRef = useRef(close);
  closeRef.current = close;

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (boxRef.current && !boxRef.current.contains(e.target as Node)) closeRef.current();
    };
    const onKey = (e: KeyboardEvent) => {
      // The Escape that cancels a Japanese conversion keeps the popover open.
      if (e.key !== "Escape" || e.isComposing || e.keyCode === 229) return;
      // The first Escape closes the suggestions of the field. Captured, so read before React hides them.
      const field = (e.target as Element | null)?.closest?.('[role="combobox"][aria-expanded="true"]');
      if (!field) closeRef.current();
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    onOpen?.(true);
    return () => onOpen?.(false);
  }, [open, onOpen]);

  // Leaving the recording with the popover open saves a typed name too.
  useEffect(() => () => closeRef.current(), []);

  useEffect(() => {
    if (locked && open) closeRef.current();
  }, [locked, open]);

  if (!list) return null;
  return (
    <div
      ref={boxRef}
      className="relative shrink-0"
      // Tab out of the popover closes it, so a typed name is saved before the recording can be deleted.
      onBlur={(e) => {
        if (open && e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) close();
      }}
    >
      <button
        type="button"
        onClick={() => (open ? close() : setOpen(true))}
        disabled={locked}
        aria-expanded={open}
        className="inline-flex h-6 items-center gap-1 rounded-md border border-border-3 px-2 text-[11px] text-sub transition-colors hover:bg-hover hover:text-ink disabled:cursor-not-allowed disabled:opacity-50"
      >
        <UsersIcon size={11} />
        {t.participants.button(list.names.length)}
      </button>
      {open && (
        <div
          role="dialog"
          aria-label={t.participants.label}
          className="absolute left-0 top-8 z-30 w-[320px] rounded-card border border-border-3 bg-popover p-2.5 shadow-pop"
        >
          <div className="px-0.5 pb-2 text-[12px] font-semibold text-ink">{t.participants.label}</div>
          <ParticipantsField list={list} onChange={change} placeholder={t.participants.name} disabled={locked} />
        </div>
      )}
    </div>
  );
}
