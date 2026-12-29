// Recurring events with a saved choice (#471, #500). The list also shows while the prompt is off, so
// that every event name the app keeps can be removed.
import { useEffect, useState } from "react";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import { isWindows } from "@/lib/platform";
import { forgetEventChoice, listEventChoices } from "@/lib/tauri";
import type { SavedEventChoice } from "@/lib/types";
import { Button } from "@/components/ui";

/** Reads the list each time it becomes `visible`, and when the prompt adds to it. */
export function SavedEvents({ visible }: { visible: boolean }) {
  const { toast, silencedCount } = useApp();
  const { t } = useI18n();
  const copy = t.settings.general.savedEvents;
  const [events, setEvents] = useState<SavedEventChoice[]>([]);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!visible) return;
    let active = true;
    listEventChoices()
      .then((list) => active && setEvents(list))
      .catch((e) => active && toast(translateError(e, t), "error"));
    return () => {
      active = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visible, silencedCount]);

  const forget = async (series: string) => {
    setBusy(true);
    try {
      await forgetEventChoice(series);
      setEvents((list) => list.filter((e) => e.series !== series));
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setBusy(false);
    }
  };

  if (!visible || events.length === 0) return null;
  return (
    <div className={cx(isWindows ? "border-t" : "border-b", "border-line px-4 py-3")}>
      <h4 className="text-[12px] font-medium text-muted">{copy.title}</h4>
      <ul aria-label={copy.title}>
        {events.map((e) => (
          <li key={e.series} className="mt-2 flex items-center justify-between gap-3">
            <span className="min-w-0 flex-1 truncate text-[13px] text-ink" title={e.title}>{e.title}</span>
            <span className="shrink-0 text-[12px] text-muted">{copy.choice[e.choice]}</span>
            <Button size="sm" className="shrink-0" disabled={busy} aria-label={copy.forgetFor(e.title)} onClick={() => void forget(e.series)}>
              {copy.forget}
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}
