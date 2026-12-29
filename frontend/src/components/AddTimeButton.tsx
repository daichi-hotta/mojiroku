// Puts the moment of the recording into the user's note (lib/noteTimes.ts).
import type { RefObject } from "react";
import { ClockIcon } from "@/components/icons";
import { useI18n } from "@/i18n";
import { timeToInsert } from "@/lib/noteTimes";

export function AddTimeButton({ field, now, disabled }: {
  field: RefObject<HTMLTextAreaElement | null>;
  /** The moment in the recording, in ms. */
  now: () => number;
  disabled?: boolean;
}) {
  const { t } = useI18n();
  const add = () => {
    const box = field.current;
    if (!box) return;
    // Without a cursor in the field the time goes to the end.
    const cursor = document.activeElement === box ? box.selectionStart : box.value.length;
    const { at, text } = timeToInsert(box.value, cursor, now());
    if (box.value.length + text.length > box.maxLength) return;
    box.focus();
    box.setSelectionRange(at, at);
    // As if typed: React hears of it, and Undo takes it back.
    document.execCommand("insertText", false, text);
    // A time before the cursor moves it along. After a new line it is there already.
    if (cursor > at) box.setSelectionRange(cursor + text.length, cursor + text.length);
  };
  return (
    <button
      type="button"
      // The field keeps its cursor.
      onMouseDown={(e) => e.preventDefault()}
      onClick={add}
      disabled={disabled}
      className="flex h-7 shrink-0 items-center gap-1.5 rounded-ctl border border-border-3 px-2.5 text-[12px] text-sub transition-colors hover:bg-hover disabled:opacity-60"
    >
      <ClockIcon size={13} />
      {t.note.addTime}
    </button>
  );
}
