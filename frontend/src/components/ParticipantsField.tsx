// Names of the people in a recording, typed while it runs (Issue #481).
import { useEffect, useId, useRef, useState, type ClipboardEvent, type KeyboardEvent } from "react";
import { translateError, useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import {
  addGuests,
  addName,
  addTyped,
  guestsToAdd,
  linesToCommas,
  nameKey,
  separators,
  suggestPeople,
  withGuests,
  type ParticipantList,
} from "@/lib/participants";
import { listSpeakerLibrary } from "@/lib/tauri";
import { PlusIcon, XIcon } from "@/components/icons";

export function ParticipantsField({
  list: saved,
  onChange,
  placeholder,
  guests,
  disabled = false,
}: {
  list: ParticipantList;
  onChange: (list: ParticipantList) => void;
  placeholder: string;
  /** People invited to the calendar event, added only with a click (#523). */
  guests?: string[];
  disabled?: boolean;
}) {
  const { t } = useI18n();
  const copy = t.participants;
  const listboxId = useId();
  const [library, setLibrary] = useState<string[]>([]);
  const [focused, setFocused] = useState(false);
  // The row chosen with the arrow keys. -1 leaves Enter to the typed name.
  const [active, setActive] = useState(-1);
  const [dismissed, setDismissed] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const wrapRef = useRef<HTMLSpanElement>(null);
  const popupRef = useRef<HTMLUListElement>(null);
  // The commas before a Japanese conversion. One typed within it adds the name when it ends.
  const composing = useRef<number | null>(null);

  // Read again at every focus, because people are added on other screens.
  useEffect(() => {
    if (!focused) return;
    let current = true;
    listSpeakerLibrary()
      .then((people) => current && setLibrary(people.map((p) => p.name)))
      .catch(() => {
        /* Names can still be typed. */
      });
    return () => {
      current = false;
    };
  }, [focused]);

  // The suggestions cover the chips of the guests, so they include them.
  const list = { ...saved, library: withGuests(library, guests) };
  const { problem } = list;
  const typed = list.draft.trim();
  const people = suggestPeople(list, guests?.length);
  const exact = people.some((name) => nameKey(name) === nameKey(typed));
  // The last row adds the text as it is typed.
  const rows = typed === "" ? [] : exact ? people : [...people, null];
  const open = focused && !dismissed && !disabled && !problem && rows.length > 0;
  const invited = guestsToAdd(list.names, guests);

  // The microphone screen has the field near the lower edge of the window.
  useEffect(() => {
    if (open) popupRef.current?.scrollIntoView({ block: "nearest" });
  }, [open, rows.length]);

  const show = (next: ParticipantList) => {
    setActive(-1);
    setDismissed(false);
    onChange(next);
  };
  // Only a new comma adds names. Those left after a refused name must not, while it is corrected.
  const type = (draft: string, commasBefore: number) => {
    const next = { ...list, draft, problem: null };
    show(separators(draft) > commasBefore ? addTyped(next) : next);
  };
  /** Add a suggested person, or the typed text for `null`. */
  const take = (row: string | null) => {
    if (row === null) show(addTyped(list));
    else {
      const { names, problem } = addName(list.names, row);
      show({ ...list, names, draft: problem ? list.draft : "", problem });
    }
    inputRef.current?.focus();
  };
  // The clicked chip goes away, and the focus with it. Suggestions closed with Escape stay closed.
  const invite = (names: string[]) => {
    setActive(-1);
    onChange(addGuests(list, names));
    inputRef.current?.focus();
  };
  const remove = (name: string) => {
    show({ ...list, names: list.names.filter((n) => n !== name), problem: null });
    inputRef.current?.focus();
  };

  const onPaste = (e: ClipboardEvent<HTMLInputElement>) => {
    const text = e.clipboardData.getData("text");
    if (!/[\r\n]/.test(text) && separators(text) === 0) return;
    e.preventDefault();
    const { value, selectionStart, selectionEnd } = e.currentTarget;
    const before = value.slice(0, selectionStart ?? value.length);
    const after = value.slice(selectionEnd ?? value.length);
    type(before + linesToCommas(text) + after, separators(before + after));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    // The Enter that ends a conversion has keyCode 229 in WebKit, where isComposing is already false.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
    if (e.key === "Enter") {
      e.preventDefault();
      if (typed !== "") take(open && active >= 0 ? rows[active] : null);
    } else if (e.key === "Tab" && !e.shiftKey && open && active >= 0) {
      // The focus still moves on, with the chosen row on the list.
      take(rows[active]);
    } else if (open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((cur) => (cur < 0 && step < 0 ? rows.length - 1 : (cur + step + rows.length) % rows.length));
    } else if (e.key === "Escape" && open) {
      setDismissed(true);
    } else if (e.key === "Backspace" && !e.repeat && list.draft === "" && list.names.length > 0) {
      // Not while the key is held to clear the text.
      remove(list.names[list.names.length - 1]);
    }
  };

  return (
    <div className="min-w-0 flex-1">
      <div className="flex flex-wrap items-center gap-1.5">
        {list.names.map((name) => (
          <span
            key={name}
            className="inline-flex h-7 max-w-[200px] shrink-0 items-center gap-1 rounded-full border border-border-2 bg-surface-2 pl-2.5 pr-1 text-[12px] text-ink"
          >
            <span className="truncate" title={name}>
              {name}
            </span>
            <button
              type="button"
              onClick={() => remove(name)}
              disabled={disabled}
              aria-label={copy.remove(name)}
              className="flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-dim transition-colors hover:bg-hover hover:text-ink disabled:opacity-60"
            >
              <XIcon size={11} />
            </button>
          </span>
        ))}
        <span ref={wrapRef} className="relative inline-flex h-7 min-w-[120px] flex-1 items-center">
          <input
            ref={inputRef}
            role="combobox"
            aria-label={copy.add}
            aria-autocomplete="list"
            aria-expanded={open}
            aria-controls={open ? listboxId : undefined}
            aria-activedescendant={open && active >= 0 ? `${listboxId}-${active}` : undefined}
            aria-invalid={problem !== null}
            autoComplete="off"
            spellCheck={false}
            value={list.draft}
            placeholder={placeholder}
            disabled={disabled}
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
            onChange={(e) => {
              if (composing.current === null) type(e.target.value, separators(list.draft));
              else show({ ...list, draft: e.target.value, problem: null });
            }}
            onCompositionStart={() => {
              composing.current = separators(list.draft);
            }}
            onCompositionEnd={(e) => {
              const before = composing.current ?? 0;
              composing.current = null;
              type(e.currentTarget.value, before);
            }}
            onPaste={onPaste}
            onKeyDown={onKeyDown}
            style={{ outline: "none" }}
            className="w-full min-w-0 bg-transparent text-[13px] text-ink placeholder:text-dim disabled:opacity-60"
          />
          {open && (
            <ul
              ref={popupRef}
              id={listboxId}
              role="listbox"
              aria-label={copy.suggestions}
              className={cx(
                "absolute top-8 z-30 w-60 rounded-card border border-border-3 bg-popover p-1.5 shadow-pop",
                // Beside the right edge there is no room for the list to the right.
                (wrapRef.current?.offsetWidth ?? 0) < 240 ? "right-0" : "left-0",
              )}
            >
              {rows.map((row, i) => (
                <li
                  key={i}
                  id={`${listboxId}-${i}`}
                  role="option"
                  aria-selected={i === active}
                  // Keep the focus in the input.
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => take(row)}
                  className={cx(
                    "flex cursor-pointer items-center gap-2 rounded-ctl px-2.5 py-2 text-[13px] text-ink hover:bg-hover",
                    i === active && "bg-hover",
                  )}
                >
                  <span className="min-w-0 flex-1 truncate">{row ?? copy.addTyped(typed)}</span>
                  {active < 0 && (row === null || nameKey(row) === nameKey(typed)) && (
                    <span aria-hidden="true" className="font-mono text-[11px] text-dim">
                      ↩
                    </span>
                  )}
                </li>
              ))}
            </ul>
          )}
        </span>
      </div>
      {invited.length > 0 && (
        <div role="group" aria-label={copy.guests} className="mt-1.5 flex flex-wrap items-center gap-1.5">
          {invited.map((name) => (
            <button
              key={name}
              type="button"
              onClick={() => invite([name])}
              disabled={disabled}
              aria-label={copy.addGuest(name)}
              className="inline-flex h-6 max-w-[200px] shrink-0 items-center gap-1 rounded-full border border-dashed border-border-2 px-2 text-[12px] text-muted transition-colors hover:bg-hover hover:text-ink disabled:opacity-60"
            >
              <PlusIcon size={11} className="shrink-0" />
              <span className="truncate" title={name}>
                {name}
              </span>
            </button>
          ))}
          {invited.length > 1 && (
            <button
              type="button"
              onClick={() => invite(invited)}
              disabled={disabled}
              className="h-6 shrink-0 rounded-full px-2 text-[12px] text-brand transition-colors hover:bg-hover disabled:opacity-60"
            >
              {copy.addAll}
            </button>
          )}
        </div>
      )}
      {problem && (
        <p role="alert" className="mt-1.5 text-[12px] text-amber">
          {problem.kind === "repeated"
            ? copy.repeated(problem.name)
            : translateError(`error.participant.${problem.kind}`, t)}
        </p>
      )}
    </div>
  );
}
