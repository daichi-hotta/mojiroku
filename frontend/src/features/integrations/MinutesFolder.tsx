import { useState } from "react";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { chooseMinutesFolder, forgetMinutesFolder } from "@/lib/tauri";
import { minutesFolderChosen } from "@/lib/minutesFolder";
import { Button } from "@/components/ui";

/** The folder that keeps the minutes as Markdown files (ADR-0092). `folder` is null while loading. */
export function MinutesFolder({ folder, onChange }: { folder: string | null; onChange: (folder: string) => void }) {
  const { toast } = useApp();
  const { t } = useI18n();
  const f = t.integrations.folder;
  const [busy, setBusy] = useState(false);

  const run = async (action: () => Promise<string | null>) => {
    if (busy) return;
    setBusy(true);
    try {
      const next = await action();
      if (next !== null) onChange(next);
    } catch (e) {
      toast(translateError(e, t), "error");
    } finally {
      setBusy(false);
    }
  };
  const choose = () =>
    void run(async () => {
      const chosen = await chooseMinutesFolder();
      if (chosen !== null) minutesFolderChosen();
      return chosen;
    });

  return (
    <div className="px-4 py-3">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold text-ink">{f.name}</div>
          <div className="mt-0.5 text-[12px] text-muted">{f.desc}</div>
        </div>
        {folder === "" && (
          <Button size="sm" variant="primary" onClick={choose} disabled={busy}>
            {f.choose}
          </Button>
        )}
        {folder && (
          <>
            <Button size="sm" variant="ghost" onClick={choose} disabled={busy} aria-label={f.changeCta}>
              {f.change}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => void run(() => forgetMinutesFolder().then(() => ""))}
              disabled={busy}
              aria-label={f.stopCta}
            >
              {f.stop}
            </Button>
          </>
        )}
      </div>
      {folder && (
        <>
          <div className="mt-2.5 truncate rounded-ctl border border-border-2 bg-surface-2 px-3 py-1.5 font-mono text-[12px] text-body" title={folder}>
            {folder}
          </div>
          <div className="mt-2 text-[12px] text-muted">{f.note}</div>
        </>
      )}
    </div>
  );
}
