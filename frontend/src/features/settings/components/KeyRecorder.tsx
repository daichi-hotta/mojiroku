import { useEffect } from "react";
import { useI18n } from "@/i18n";
import { askForKeys, useRegisteredKeys } from "@/lib/tauri";
import { Button } from "@/components/ui";
import { pressedKeys } from "../dictationKeys";

/** Takes the next keys that are pressed. `alone` lists the keys that may be used without another one. */
export function KeyRecorder({ alone: allowedAlone, onKeys, onCancel }: {
  alone?: string[];
  onKeys: (keys: string) => void;
  onCancel: () => void;
}) {
  const { t } = useI18n();
  useEffect(() => {
    void askForKeys(true).catch(() => {});
    return () => void askForKeys(false).catch(() => {});
  }, []);
  useRegisteredKeys(onKeys);
  useEffect(() => {
    let alone: string | null = null;
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") return onCancel();
      // Windows repeats a held key. Rust presses a key without a name along with the right Alt key.
      if (e.repeat || !e.code || e.code === "Unidentified") return;
      const keys = pressedKeys(e);
      alone = !keys && !alone && allowedAlone?.includes(e.code) ? e.code : null;
      if (keys) onKeys(keys);
    };
    const up = (e: KeyboardEvent) => {
      if (e.code === alone) onKeys(e.code);
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
    };
  }, [allowedAlone, onKeys, onCancel]);
  return (
    <div role="status" className="flex items-center gap-3 border-t border-line px-4 py-3">
      <p className="min-w-0 flex-1 text-[12px] text-body">{t.settings.dictation.pressKeys}</p>
      <Button size="sm" onClick={onCancel}>{t.common.cancel}</Button>
    </div>
  );
}
