// Names of the people in a recording, typed while it runs (Issue #481).
import { useEffect, useId, useRef, useState, type ClipboardEvent, type KeyboardEvent } from "react";
import { translateError, useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import {
  addName,
  addTyped,
  linesToCommas,
  nameKey,
  separators,
  suggestPeople,
  type ParticipantList,
  type ParticipantProblem,
} from "@/lib/participants";
import { listSpeakerLibrary } from "@/lib/tauri";
import { XIcon } from "@/components/icons";

export function ParticipantsField({
  list,
  onChange,
  placeholder,
  disabled = false,
}: {
  list: ParticipantList;
  onChange: (list: ParticipantList) => void;
  placeholder: string;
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
  const [problem, setProblem] = useState<ParticipantProblem | null>(null);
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

  const typed = list.draft.trim();
  const people = suggestPeople(list, library);
  const exact = people.some((name) => nameKey(name) === nameKey(typed));
  // The last row adds the text as it is typed.
  const rows = typed === "" ? [] : exact ? people : [...people, null];
  const open = focused && !dismissed && !disabled && !problem && rows.length > 0;

  // The microphone screen has the field near the lower edge of the window.
  useEffect(() => {
    if (open) popupRef.current?.scrollIntoView({ block: "nearest" });
  }, [open, rows.length]);

  const show = (next: ParticipantList, problem: ParticipantProblem | null) => {
    setProblem(problem);
    setActive(-1);
    setDismissed(false);
    onChange(next);
  };
  const add = (draft: string) => {
    const { problem, ...next } = addTyped({ names: list.names, draft });
    show(next, problem);
  };
  // Only a new comma adds names. Those left after a refused name must not, while it is corrected.
  const type = (draft: string, commasBefore: number) => {
    if (separators(draft) > commasBefore) add(draft);
    else show({ ...list, draft }, null);
  };
  /** Add a person of the library, or the typed text for `null`. */
  const take = (row: string | null) => {
    // The library knows how the name is written.
    const person = row ?? people.find((name) => nameKey(name) === nameKey(typed));
    if (person === undefined) add(list.draft);
    else {
      const { names, problem } = addName(list.names, person);
      show({ names, draft: problem ? list.draft : "" }, problem);
    }
    inputRef.current?.focus();
  };
  const remove = (name: string) => {
    setProblem(null);
    onChange({ ...list, names: list.names.filter((n) => n !== name) });
    inputRef.current?.focus();
  };

  const onPaste = (e: ClipboardEvent<HTMLInputElement>) => {
    const text = e.clipboardData.getData("text");
    if (!/[\r\n]/.test(text)) return;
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
    } else if (open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((cur) => (cur < 0 && step < 0 ? rows.length - 1 : (cur + step + rows.length) % rows.length));
    } else if (e.key === "Escape" && open) {
      setDismissed(true);
    } else if (e.key === "Backspace" && list.draft === "" && list.names.length > 0) {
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
              else show({ ...list, draft: e.target.value }, null);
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
