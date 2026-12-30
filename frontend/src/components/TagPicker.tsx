// Tags to click on and a field for a new one, inside a popover.
import { useRef, useState } from "react";
import { useI18n } from "@/i18n";
import { XIcon } from "@/components/icons";
import { Button, Chip } from "@/components/ui";
import { useUnsavedText } from "@/lib/unsavedText";

const key = (tag: string) => tag.normalize("NFKC").toLowerCase();

export function TagPicker({
  tags,
  partly = [],
  known,
  busy,
  onToggle,
  onAdd,
}: {
  /** Those that are on. */
  tags: string[];
  /** Those that only some of several recordings have. They can be put on the others or taken off. */
  partly?: string[];
  /** Every tag in use. */
  known: string[];
  busy: boolean;
  onToggle: (tag: string, on: boolean) => void;
  /** Whether it was saved. A refused tag stays in the field. */
  onAdd: (tag: string) => Promise<boolean>;
}) {
  const { t } = useI18n();
  const [draft, setDraft] = useState("");
  useUnsavedText(draft.trim() !== "");
  const input = useRef<HTMLInputElement>(null);
  const add = async () => {
    // The next one may be in the field when this one is saved.
    if (!busy && draft.trim() && (await onAdd(draft))) setDraft((now) => (now === draft ? "" : now));
    input.current?.focus();
  };
  // Those that are on first, also when they are new.
  const first = [...tags, ...partly];
  const all = [...first, ...known.filter((k) => !first.some((tag) => key(tag) === key(k)))];
  return (
    <div role="group" aria-label={t.tags.label} className="p-1">
      <div className="pb-2 text-[12px] font-semibold text-ink">{t.tags.label}</div>
      {all.length > 0 && (
        <div className="mb-2.5 flex max-h-40 flex-wrap gap-1.5 overflow-y-auto">
          {all.map((tag) => {
            const on = tags.includes(tag);
            const some = partly.includes(tag);
            return (
              <span key={tag} className="inline-flex items-center">
                <Chip active={on} pressed={some ? "mixed" : on} onClick={() => !busy && onToggle(tag, !on)} className={some ? "border-dashed" : undefined}>
                  {tag}
                </Chip>
                {some && (
                  <button
                    aria-label={t.tags.takeOff(tag)}
                    title={t.tags.takeOff(tag)}
                    onClick={() => !busy && onToggle(tag, false)}
                    className="ml-0.5 rounded-full p-1.5 text-sub hover:bg-hover hover:text-body"
                  >
                    <XIcon size={12} />
                  </button>
                )}
              </span>
            );
          })}
        </div>
      )}
      <div className="flex items-center gap-2">
        <input
          ref={input}
          autoFocus
          value={draft}
          maxLength={40}
          aria-label={t.tags.new}
          placeholder={t.tags.new}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            // Enter and Escape that end a Japanese conversion do nothing else (229 in WebKit).
            if (e.nativeEvent.isComposing || e.keyCode === 229) e.nativeEvent.stopPropagation();
            else if (e.key === "Enter") void add();
          }}
          className="min-w-0 flex-1 rounded-ctl border border-border-2 bg-surface-2 px-3 py-1.5 text-[13px] text-ink placeholder:text-faint focus:border-brand focus:outline-none"
        />
        <Button size="sm" variant="secondary" onClick={() => void add()} disabled={busy || !draft.trim()}>
          {t.tags.save}
        </Button>
      </div>
    </div>
  );
}
