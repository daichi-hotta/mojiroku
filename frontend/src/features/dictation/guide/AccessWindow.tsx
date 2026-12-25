// The small window beside System Settings that shows what to click there (ADR-0065). Rust opens it,
// moves it along with System Settings, and closes it once macOS allows mojiroku.
import { useEffect, useState } from "react";
import { detectLocale, dicts, resolveLocale, type Locale } from "@/i18n";
import { closeAccessGuide, getSettings, returnToSystemSettings } from "@/lib/tauri";
import { cx } from "@/lib/cx";
import { BrandMark, XIcon } from "@/components/icons";
import { IconButton } from "@/components/ui";
import { GuidePicture } from "./GuidePicture";
import { useGuide } from "./useGuide";

export function AccessWindow() {
  const [lang, setLang] = useState<Locale>(detectLocale);
  useEffect(() => {
    getSettings().then((s) => setLang(resolveLocale(s.language)), () => {});
  }, []);
  const t = dicts[lang];
  const { texts, step, goTo, picture } = useGuide(t);
  return (
    <main
      onPointerUp={() => void returnToSystemSettings()}
      className="flex h-screen flex-col overflow-hidden bg-surface text-body"
    >
      <header className="flex items-center gap-2 py-2 pl-4 pr-2.5">
        <BrandMark size={20} />
        <h1 className="flex-1 text-[13px] font-semibold text-ink">{t.dictation.access.windowTitle}</h1>
        <IconButton label={t.common.close} onClick={() => void closeAccessGuide()}><XIcon size={14} /></IconButton>
      </header>
      <div className="relative h-[236px] shrink-0">{picture && <GuidePicture {...picture} closeUp />}</div>
      <div className="flex flex-1 flex-col justify-between px-4 pb-3 pt-3.5">
        <p className="flex gap-2.5 text-[14px] font-medium leading-[22px] text-ink">
          <span className="font-mono text-[13px] text-muted">{step + 1}</span>
          <span className="text-balance">{texts[step]}</span>
        </p>
        <div className="flex gap-1.5">
          {texts.map((text, i) => (
            <button
              key={text}
              type="button"
              aria-label={`${t.dictation.access.step(i + 1)}: ${text}`}
              aria-current={i === step ? "step" : undefined}
              onClick={() => goTo(i)}
              className="flex h-5 items-center"
            >
              <span
                className={cx(
                  "block h-1.5 rounded-full transition-[width,background-color] duration-300",
                  i === step ? "w-5 bg-live" : "w-1.5 bg-border-3",
                )}
              />
            </button>
          ))}
        </div>
      </div>
    </main>
  );
}
