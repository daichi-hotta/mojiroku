// The settings of dictation into other apps (ADR-0065) and of its history (ADR-0072).
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { translateError, useI18n } from "@/i18n";
import type { Dict } from "@/i18n/ja";
import { requestDictationAccess } from "@/lib/tauri";
import { Button } from "@/components/ui";
import { HELD_ALONE, keysLabel, pressedKeys } from "@/features/settings/dictationKeys";
import { SelectRow, SettingsCard, ToggleRow } from "@/features/settings/SettingsView";
import type { DictationState } from "./useDictation";

const COMBINATIONS = ["Control+Shift+Space", "Alt+Space", "Alt+Shift+KeyD"];
/** The entry of the list that waits for the user's own keys. */
const OTHER = "other";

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

/** The names of the keys that can be held, with the user's own ones if they are none of ours. */
export function keyOptions(shortcut: string, td: Dict["settings"]["dictation"]) {
  const options = [
    { value: "MetaRight", label: td.rightCommand },
    { value: "AltRight", label: td.rightOption },
    { value: "Fn", label: "fn" },
    ...COMBINATIONS.map((value) => ({ value, label: keysLabel(value) })),
  ];
  if (!options.some((o) => o.value === shortcut)) options.push({ value: shortcut, label: keysLabel(shortcut) });
  return options;
}

export function DictationSettings({
  dictation: { cfg, status, error, save, enabled },
  onKeepHistory,
  onDeleteAll,
}: {
  dictation: DictationState;
  onKeepHistory: (keep: boolean) => void;
  /** Missing while there is no history to delete. */
  onDeleteAll?: () => void;
}) {
  const { t } = useI18n();
  const td = t.settings.dictation;
  const [recordsKeys, setRecordsKeys] = useState(false);
  // Leaving the page unmounts it, which ends the wait for keys (#459).
  const stopRecording = useCallback(() => setRecordsKeys(false), []);
  const chooseKeys = useCallback((keys: string) => {
    setRecordsKeys(false);
    void save({ dictation_shortcut: keys, dictation_enabled: true });
  }, [save]);

  if (!cfg) return null;
  const shortcut = cfg.dictation_shortcut;
  const options = [...keyOptions(shortcut, td), { value: OTHER, label: td.otherKeys }];
  // Keys that another app holds keep dictation off. Choosing others then turns it on.
  const choosesKeys = enabled || error !== null;
  return (
    <>
      <SettingsCard>
        <ToggleRow
          title={td.title}
          desc={td.desc}
          checked={enabled}
          onChange={(v) => {
            stopRecording();
            void save({ dictation_enabled: v });
          }}
        />
        {choosesKeys && (
          <SelectRow
            title={td.shortcut}
            desc={shortcut === "Fn" ? td.fnHint : undefined}
            value={recordsKeys ? OTHER : shortcut}
            onChange={(v) => (v === OTHER ? setRecordsKeys(true) : chooseKeys(v))}
            options={options}
          />
        )}
        {choosesKeys && recordsKeys && <KeyRecorder onKeys={chooseKeys} onCancel={stopRecording} />}
        {enabled && (
          <ToggleRow
            title={td.sounds}
            checked={cfg.dictation_sounds}
            onChange={(v) => void save({ dictation_sounds: v })}
          />
        )}
        <ToggleRow
          title={td.history}
          desc={td.historyDesc}
          checked={cfg.dictation_history}
          onChange={onKeepHistory}
          last
        />
        {enabled && status && !status.shortcut && <Note>{td.keysRefused}</Note>}
        {enabled && status && !status.accessibility && (
          <Note action={<Button size="sm" onClick={() => void requestDictationAccess()}>{td.allow}</Button>}>
            {status.access_by_hand ? td.addByHand : td.needsAccess}
          </Note>
        )}
        {enabled && status && !status.microphone && <Note>{td.needsMicrophone}</Note>}
        {enabled && status && !status.speech_model && <Note>{td.needsSpeechModel}</Note>}
      </SettingsCard>
      {error !== null && <p role="alert" className="mt-2 ml-0.5 text-[12px] text-red">{translateError(error, t)}</p>}
      {onDeleteAll && (
        <button type="button" className="mt-5 text-[13px] text-danger hover:underline" onClick={onDeleteAll}>
          {td.deleteAll}
        </button>
      )}
    </>
  );
}
