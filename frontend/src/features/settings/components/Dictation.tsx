// Dictation into other apps (ADR-0065).
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { translateError, useI18n } from "@/i18n";
import { dictationStatus, getSettings, requestDictationAccess, setSettings, type DictationStatus } from "@/lib/tauri";
import type { Settings } from "@/lib/types";
import { Button } from "@/components/ui";
import { GroupLabel, SelectRow, SettingsCard, ToggleRow } from "../SettingsView";

/** Keys to hold, in the notation Rust registers, and as macOS writes them. */
const SHORTCUTS = [
  { value: "Control+Shift+Space", label: "⌃⇧ Space" },
  { value: "Alt+Space", label: "⌥ Space" },
  { value: "Alt+Shift+KeyD", label: "⌥⇧ D" },
];

type Patch = Partial<Pick<Settings, "dictation_enabled" | "dictation_shortcut">>;

const Note = ({ children, action }: { children: ReactNode; action?: ReactNode }) => (
  <div className="flex items-center gap-3 border-t border-line px-4 py-3">
    <p className="min-w-0 flex-1 text-[12px] text-amber">{children}</p>
    {action}
  </div>
);

export function Dictation() {
  const { t } = useI18n();
  const td = t.settings.dictation;
  const [cfg, setCfg] = useState<Settings | null>(null);
  const [status, setStatus] = useState<DictationStatus | null>(null);
  const [error, setError] = useState<unknown>(null);
  const enabled = cfg?.dictation_enabled ?? false;

  const check = useCallback(() => dictationStatus().then(setStatus, () => {}), []);
  useEffect(() => {
    getSettings().then(setCfg, () => {});
  }, []);
  // The permission changes in System Settings, so look again when the user comes back.
  const keys = cfg?.dictation_shortcut;
  useEffect(() => {
    if (!enabled) return;
    void check();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, [enabled, keys, check]);

  // Rust refuses a shortcut it cannot register, so show a change only once it is saved.
  const save = async (patch: Patch) => {
    setError(null);
    try {
      const next = { ...(await getSettings()), ...patch };
      await setSettings(next);
      setCfg(next);
    } catch (e) {
      setError(e);
    }
  };

  if (!cfg) return null;
  const shortcut = cfg.dictation_shortcut;
  const known = SHORTCUTS.some((s) => s.value === shortcut);
  // Keys that another app holds keep dictation off. Choosing others then turns it on.
  const choosesKeys = enabled || error !== null;
  return (
    <>
      <GroupLabel>{td.group}</GroupLabel>
      <SettingsCard>
        <ToggleRow
          title={td.title}
          desc={td.desc}
          checked={enabled}
          onChange={(v) => void save({ dictation_enabled: v })}
          last={!choosesKeys}
        />
        {choosesKeys && (
          <SelectRow
            title={td.shortcut}
            value={shortcut}
            onChange={(v) => void save({ dictation_shortcut: v, dictation_enabled: true })}
            options={known ? SHORTCUTS : [...SHORTCUTS, { value: shortcut, label: shortcut }]}
            last
          />
        )}
        {enabled && status && !status.shortcut && <Note>{td.keysRefused}</Note>}
        {enabled && status && !status.accessibility && (
          <Note action={<Button size="sm" onClick={() => void requestDictationAccess()}>{td.allow}</Button>}>
            {status.access_by_hand ? td.addByHand : td.needsAccess}
          </Note>
        )}
        {enabled && status && !status.microphone && <Note>{td.needsMicrophone}</Note>}
        {enabled && status && !status.speech_model && <Note>{td.needsSpeechModel}</Note>}
        {enabled && status?.speech_model && !status.cleanup_model && <Note>{td.noCleanup}</Note>}
      </SettingsCard>
      {error !== null && <p role="alert" className="mt-2 ml-0.5 text-[12px] text-red">{translateError(error, t)}</p>}
    </>
  );
}
