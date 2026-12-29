import type { Dispatch, SetStateAction } from "react";

import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { getSettings, setSettings } from "@/lib/tauri";
import type { Settings } from "@/lib/types";

const pick = (from: Settings, p: Partial<Settings>): Partial<Settings> =>
  Object.fromEntries(Object.keys(p).map((key) => [key, from[key as keyof Settings]]));

/**
 * Share partial settings updates across settings and integrations. With `undo`, the screen shows
 * the saved values again when a save fails.
 */
export function useSettingsPatch(
  cfg: Settings | null,
  setCfg: Dispatch<SetStateAction<Settings | null>>,
) {
  const { toast } = useApp();
  const { t } = useI18n();
  return (p: Partial<Settings>, onSaved?: () => void, undo?: boolean) => {
    if (!cfg) return;
    // `cfg` may be older than the screen when the caller waited for something.
    setCfg((now) => ({ ...(now ?? cfg), ...p }));
    void (async () => {
      try {
        const cur = await getSettings();
        await setSettings({ ...cur, ...p });
        onSaved?.();
      } catch (e) {
        if (undo) {
          const saved = await getSettings().catch(() => null);
          // A choice made since then stays.
          const refused = (now: Settings) => (Object.keys(p) as (keyof Settings)[]).every((key) => now[key] === p[key]);
          setCfg((now) => (now && saved && refused(now) ? { ...now, ...pick(saved, p) } : now));
        }
        toast(t.settings.saveFailed(translateError(e, t)), "error");
      }
    })();
  };
}
