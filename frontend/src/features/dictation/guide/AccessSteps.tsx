// How to allow mojiroku in System Settings, on the dictation page (ADR-0065).
import { useState } from "react";
import { useI18n } from "@/i18n";
import { requestDictationAccess } from "@/lib/tauri";
import { cx } from "@/lib/cx";
import { PauseIcon, PlayIcon } from "@/components/icons";
import { Button } from "@/components/ui";
import { GuidePicture } from "./GuidePicture";
import { useGuide } from "./useGuide";

export function AccessSteps() {
  const { t } = useI18n();
  const ta = t.dictation.access;
  const { texts, step, goTo, steps, picture } = useGuide(t);
  const [paused, setPaused] = useState(false);
  return (
    <section className="mt-5">
      <div className="flex items-end justify-between gap-6">
        <div>
          <h2 className="text-[15px] font-semibold text-ink">{ta.title}</h2>
          <p className="mt-1 text-[13px] text-muted">{ta.why}</p>
        </div>
        <Button variant="primary" onClick={() => void requestDictationAccess()}>{ta.open}</Button>
      </div>
      <div className="relative mt-5 h-[436px] overflow-hidden rounded-card">
        {picture && <GuidePicture {...picture} paused={paused} />}
        <button
          type="button"
          aria-label={paused ? ta.play : ta.pause}
          onClick={() => setPaused(!paused)}
          className="absolute bottom-3 right-3 flex h-8 w-8 items-center justify-center rounded-full border border-border bg-surface text-ink motion-reduce:hidden"
        >
          {paused ? <PlayIcon size={14} /> : <PauseIcon size={14} />}
        </button>
      </div>
      <div ref={steps} className="mt-5 flex gap-5">
        {texts.map((text, i) => (
          <button
            key={text}
            type="button"
            aria-current={i === step ? "step" : undefined}
            onClick={() => {
              goTo(i);
              setPaused(false);
            }}
            className={cx("flex flex-1 flex-col text-left text-[13px] leading-5", i === step ? "text-ink" : "text-muted")}
          >
            <span className="mb-2.5 block h-0.5 overflow-hidden bg-border">
              {i === step && <span className="block h-full origin-left scale-x-(--progress) bg-live motion-reduce:scale-x-100" />}
            </span>
            <span className="flex gap-2">
              <span className="font-mono text-[12px] leading-5">{i + 1}</span>
              <span className="font-medium">{text}</span>
            </span>
          </button>
        ))}
      </div>
    </section>
  );
}
