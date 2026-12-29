import type { Dispatch, SetStateAction } from "react";

import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { getSettings, setSettings } from "@/lib/tauri";
import type { Settings } from "@/lib/types";

/**
 * Share partial settings updates across settings and integrations. `undo` is what the screen shows
 * again when the save fails.
 */
export function useSettingsPatch(
  cfg: Settings | null,
  setCfg: Dispatch<SetStateAction<Settings | null>>,
) {
  const { toast } = useApp();
  const { t } = useI18n();
  return (p: Partial<Settings>, onSaved?: () => void, undo?: Partial<Settings>) => {
    if (!cfg) return;
    setCfg({ ...cfg, ...p });
    void (async () => {
      try {
        const cur = await getSettings();
        await setSettings({ ...cur, ...p });
        onSaved?.();
      } catch (e) {
        if (undo) setCfg((now) => now && { ...now, ...undo });
        toast(t.settings.saveFailed(translateError(e, t)), "error");
      }
    })();
  };
}
