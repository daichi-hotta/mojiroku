// The keys that start and stop a recording while another app is in front.
import { useCallback, useEffect, useRef, useState } from "react";
import { useI18n } from "@/i18n";
import { isWindows } from "@/lib/platform";
import { recordShortcutWorks } from "@/lib/tauri";
import type { Settings } from "@/lib/types";
import { keysLabel } from "../dictationKeys";
import { SelectRow } from "../SettingsView";
import { KeyRecorder } from "./KeyRecorder";

// Browsers on Windows reload a page with Ctrl+Shift+R.
const COMBINATIONS = isWindows
  ? ["Control+Alt+KeyR", "Alt+Shift+KeyR"]
  : ["Control+Alt+KeyR", "Control+Shift+KeyR", "Alt+Shift+KeyR"];
/** The entry of the list that waits for the user's own keys. */
const OTHER = "other";

export function RecordKeys({
  keys,
  visible,
  saves,
  onChange,
}: {
  keys: string;
  visible: boolean;
  /** How often the settings were saved. Each time, Rust tries again to get keys that it could not have. */
  saves: number;
  onChange: (patch: Pick<Settings, "record_shortcut">) => void;
}) {
  const { t } = useI18n();
  const tk = t.settings.general.recordKeys;
  const [waits, setWaits] = useState(false);
  const stopWaiting = useCallback(() => setWaits(false), []);
  // Another app may hold the saved keys since the start.
  const [works, setWorks] = useState(true);
  useEffect(() => {
    if (visible) recordShortcutWorks().then(setWorks).catch(() => {});
  }, [visible, saves]);
  // The section stays mounted while another one is shown, and must not take keys there.
  useEffect(() => {
    if (!visible) stopWaiting();
  }, [visible, stopWaiting]);
  const save = useRef(onChange);
  save.current = onChange;
  const choose = useCallback((next: string) => {
    setWaits(false);
    save.current({ record_shortcut: next });
  }, []);

  const values = keys && !COMBINATIONS.includes(keys) ? [...COMBINATIONS, keys] : COMBINATIONS;
  return (
    <>
      <SelectRow
        title={tk.title}
        desc={tk.desc}
        value={waits ? OTHER : keys}
        onChange={(v) => (v === OTHER ? setWaits(true) : choose(v))}
        options={[
          { value: "", label: tk.none },
          ...values.map((value) => ({ value, label: keysLabel(value) })),
          { value: OTHER, label: t.settings.dictation.otherKeys },
        ]}
        last
      />
      {waits && visible && <KeyRecorder onKeys={choose} onCancel={stopWaiting} />}
      {!works && !waits && <p className="border-t border-line px-4 py-3 text-[12px] text-amber">{tk.refused}</p>}
    </>
  );
}
