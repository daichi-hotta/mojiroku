// Dictation into other apps (ADR-0065).
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { translateError, useI18n } from "@/i18n";
import { dictationStatus, getSettings, requestDictationAccess, setSettings, type DictationStatus } from "@/lib/tauri";
import type { Settings } from "@/lib/types";
import { Button } from "@/components/ui";
import { HELD_ALONE, keysLabel, pressedKeys } from "../dictationKeys";
import { SelectRow, SettingsCard, ToggleRow } from "../SettingsView";

const COMBINATIONS = ["Control+Shift+Space", "Alt+Space", "Alt+Shift+KeyD"];
/** The entry of the list that waits for the user's own keys. */
const OTHER = "other";

type Patch = Partial<Pick<Settings, "dictation_enabled" | "dictation_shortcut" | "dictation_sounds">>;

const Note = ({ children, action }: { children: ReactNode; action?: ReactNode }) => (
  <div className="flex items-center gap-3 border-t border-line px-4 py-3">
    <p className="min-w-0 flex-1 text-[12px] text-amber">{children}</p>
    {action}
  </div>
);

/** Takes the next keys that are pressed. */
function KeyRecorder({ onKeys, onCancel }: { onKeys: (keys: string) => void; onCancel: () => void }) {
  const { t } = useI18n();
  useEffect(() => {
    let alone: string | null = null;
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") return onCancel();
      const keys = pressedKeys(e);
      alone = !keys && !alone && HELD_ALONE.includes(e.code) ? e.code : null;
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
  }, [onKeys, onCancel]);
  return (
    <div role="status" className="flex items-center gap-3 border-t border-line px-4 py-3">
      <p className="min-w-0 flex-1 text-[12px] text-body">{t.settings.dictation.pressKeys}</p>
      <Button size="sm" onClick={onCancel}>{t.common.cancel}</Button>
    </div>
  );
}

export function Dictation() {
  const { t } = useI18n();
  const td = t.settings.dictation;
  const [cfg, setCfg] = useState<Settings | null>(null);
  const [status, setStatus] = useState<DictationStatus | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [recordsKeys, setRecordsKeys] = useState(false);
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
  const save = useCallback(async (patch: Patch) => {
    setError(null);
    try {
      const next = { ...(await getSettings()), ...patch };
      await setSettings(next);
      setCfg(next);
    } catch (e) {
      setError(e);
    }
  }, []);
  // Leaving the page unmounts it, which ends the wait for keys (#459).
  const stopRecording = useCallback(() => setRecordsKeys(false), []);
  const chooseKeys = useCallback((keys: string) => {
    setRecordsKeys(false);
    void save({ dictation_shortcut: keys, dictation_enabled: true });
  }, [save]);

  if (!cfg) return null;
  const shortcut = cfg.dictation_shortcut;
  const options = [
    { value: "MetaRight", label: td.rightCommand },
    { value: "AltRight", label: td.rightOption },
    { value: "Fn", label: "fn" },
    ...COMBINATIONS.map((value) => ({ value, label: keysLabel(value) })),
  ];
  if (!options.some((o) => o.value === shortcut)) options.push({ value: shortcut, label: keysLabel(shortcut) });
  options.push({ value: OTHER, label: td.otherKeys });
  // Keys that another app holds keep dictation off. Choosing others then turns it on.
  const choosesKeys = enabled || error !== null;
  const ready = enabled && status?.shortcut && status.accessibility && status.microphone && status.speech_model;
  return (
    <>
      {ready && <p className="mt-2 text-[13px] text-body">{td.ready(options.find((o) => o.value === shortcut)?.label ?? "")}</p>}
      <div className="mt-5"><SettingsCard>
        <ToggleRow
          title={td.title}
          desc={td.desc}
          checked={enabled}
          onChange={(v) => {
            stopRecording();
            void save({ dictation_enabled: v });
          }}
          last={!choosesKeys}
        />
        {choosesKeys && (
          <SelectRow
            title={td.shortcut}
            desc={shortcut === "Fn" ? td.fnHint : undefined}
            value={recordsKeys ? OTHER : shortcut}
            onChange={(v) => (v === OTHER ? setRecordsKeys(true) : chooseKeys(v))}
            options={options}
            last={!enabled}
          />
        )}
        {choosesKeys && recordsKeys && <KeyRecorder onKeys={chooseKeys} onCancel={stopRecording} />}
        {enabled && (
          <ToggleRow
            title={td.sounds}
            checked={cfg.dictation_sounds}
            onChange={(v) => void save({ dictation_sounds: v })}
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
      </SettingsCard></div>
      {error !== null && <p role="alert" className="mt-2 ml-0.5 text-[12px] text-red">{translateError(error, t)}</p>}
    </>
  );
}
