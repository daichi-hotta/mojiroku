// Puts the moment of the recording into the user's note (lib/noteTimes.ts).
import { useRef, type FocusEvent, type RefObject } from "react";
import { ClockIcon } from "@/components/icons";
import { useI18n } from "@/i18n";
import { useApp } from "@/lib/app";
import { timeToInsert } from "@/lib/noteTimes";

/** For the field: until the user was in it, its cursor is where the browser put it and says nothing. */
export const markCursor = (e: FocusEvent<HTMLTextAreaElement>) => {
  e.currentTarget.dataset.cursor = "placed";
};

export function AddTimeButton({ field, now, disabled }: {
  field: RefObject<HTMLTextAreaElement | null>;
  /** The moment in the recording, in ms. */
  now: () => number | Promise<number>;
  disabled?: boolean;
}) {
  const { t } = useI18n();
  const { toast } = useApp();
  const asking = useRef(false);
  const add = async () => {
    if (asking.current) return;
    asking.current = true;
    const ms = await now();
    asking.current = false;
    // The user may have typed on, or left the screen.
    const box = field.current;
    if (!box || box.disabled) return;
    const cursor = box.dataset.cursor ? box.selectionStart : null;
    const { at, text } = timeToInsert(box.value, cursor, ms);
    if (box.value.length + text.length > box.maxLength) {
      toast(t.note.full, "info");
      return;
    }
    box.focus();
    box.setSelectionRange(at, at);
    // As if typed: React hears of it, and Undo takes it back.
    document.execCommand("insertText", false, text);
    // A time before the cursor moves it along. After a new line it is there already.
    if (cursor !== null && cursor > at) box.setSelectionRange(cursor + text.length, cursor + text.length);
  };
  return (
    <button
      type="button"
      // The field keeps its cursor.
      onMouseDown={(e) => e.preventDefault()}
      onClick={() => void add()}
      disabled={disabled}
      className="flex h-7 shrink-0 items-center gap-1.5 rounded-ctl border border-border-3 px-2.5 text-[12px] text-sub transition-colors hover:bg-hover disabled:opacity-60"
    >
      <ClockIcon size={13} />
      {t.note.addTime}
    </button>
  );
}
