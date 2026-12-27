// The first dictation, right after macOS allowed mojiroku (ADR-0065).
import { useState } from "react";
import { useI18n } from "@/i18n";
import { useDictationKey } from "@/lib/tauri";
import { cx } from "@/lib/cx";
import { CheckIcon } from "@/components/icons";
import { Button } from "@/components/ui";

export function TryDictation({ keys, onDone }: { keys: string; onDone: () => void }) {
  const { t } = useI18n();
  const ta = t.dictation.access;
  const [text, setText] = useState("");
  const [isDown, setIsDown] = useState(false);
  useDictationKey(setIsDown);
  return (
    <section className="mt-7">
      <p role="status" className="flex items-center gap-2.5 text-[13px] text-muted">
        <span className="flex h-6 w-6 items-center justify-center rounded-full bg-brand text-on-brand">
          <CheckIcon size={13} strokeWidth={2.4} />
        </span>
        {ta.allowed}
      </p>
      <h2 className="mt-7 text-[22px] font-bold text-ink">{ta.tryTitle}</h2>
      <p className="mt-2 text-[13px] text-body">{ta.tryHow}</p>
      <textarea
        autoFocus
        aria-label={ta.tryTitle}
        value={text}
        onChange={(e) => setText(e.target.value)}
        className="mt-5 block h-30 w-full resize-none rounded-card border border-brand bg-surface px-5 py-4 text-[15px] leading-7 text-speech"
      />
      <div className="mt-9 flex flex-col items-center gap-9">
        <kbd
          className={cx(
            "flex h-19 min-w-19 items-center justify-center rounded-card border px-4 font-sans text-[18px] transition-[background-color,transform] duration-100",
            isDown ? "translate-y-0.5 border-live bg-live text-on-live" : "border-border-3 bg-surface text-ink",
          )}
        >
          {keys}
        </kbd>
        {text.trim() ? (
          <Button variant="primary" onClick={onDone}>{ta.begin}</Button>
        ) : (
          <Button onClick={onDone}>{ta.skip}</Button>
        )}
      </div>
    </section>
  );
}
