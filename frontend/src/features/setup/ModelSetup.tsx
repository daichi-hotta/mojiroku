// Initial transcription model setup (#112).
//
// Explain downloads before the first transcription.
import { useState } from "react";
import { translateError, useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import {
  LIVE_MODEL_FILE,
  NEMOTRON_MODEL_FILE,
  VAD_MODEL_FILE,
  startModelDownload,
  useModelDownloads,
  type ModelDownload,
} from "@/lib/modelDownloads";
import { isWindows } from "@/lib/platform";
import { ProgressBar } from "@/components/ui";
import { CpuIcon } from "@/components/icons";

const SETUP_FILES = [LIVE_MODEL_FILE, VAD_MODEL_FILE] as const;

/**
 * Required live and default transcription models.
 */
export function useLiveModels() {
  const { downloads } = useModelDownloads();
  const models = SETUP_FILES.map((f) => downloads[f]);
  const known = models.every((m) => m !== undefined);
  const ready = known ? models.every((m) => m!.status === "ready") : null;
  return { ready, models: models.filter((m): m is ModelDownload => !!m) };
}

export function ModelSetupCard({
  variant,
  className,
}: {
  /** Use different prompts on home and in meetings. */
  variant: "home" | "meeting" | "live";
  className?: string;
}) {
  const { t } = useI18n();
  const { ready, models } = useLiveModels();
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (ready !== false) return null;
  const copy = t.setup[variant];
  // Omit model names.
  const missing = models.filter((m) => m.status !== "ready");
  const downloading = missing.some((m) => m.status === "downloading");
  const total = missing.reduce((n, m) => n + m.size_bytes, 0);
  const done = missing.reduce((n, m) => n + m.downloaded_bytes, 0);
  const percent = Math.min(100, Math.floor((done * 100) / Math.max(1, total)));
  const failed = error ?? missing.find((m) => m.error)?.error ?? null;
  const start = async () => {
    setStarting(true);
    setError(null);
    try {
      for (const m of missing) if (m.status !== "downloading") await startModelDownload(m.file);
      // So that it can run once before the first transcript needs it (ADR-0084). A Mac has no such wait.
      if (isWindows) await startModelDownload(NEMOTRON_MODEL_FILE);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setStarting(false);
    }
  };
  const busy = starting || downloading;
  const button = (
    <button
      onClick={() => void start()}
      disabled={busy}
      className="bg-brand-gradient inline-flex h-9 shrink-0 items-center gap-2 rounded-btn px-4 text-[13px] font-medium text-on-brand transition-[filter] hover:brightness-110 disabled:opacity-60"
    >
      {busy ? `${t.job.stages.download} · ${percent}%` : failed ? t.common.retry : t.settings.models.fetch}
    </button>
  );
  return (
    <div
      className={cx(
        "rounded-card border border-brand/30 bg-brand/8 px-4 py-3.5",
        variant === "live" && "text-left",
        className,
      )}
    >
      <div className="flex items-center gap-3">
        <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl bg-brand/15 text-brand-light">
          <CpuIcon size={16} />
        </span>
        <div className="min-w-0 flex-1">
          <div className="text-[14px] font-semibold text-ink">{copy.title}</div>
          <p className="mt-0.5 text-[12px] leading-relaxed text-muted">{copy.body}</p>
          {downloading && <ProgressBar className="mt-2" value={done / Math.max(1, total)} />}
          {failed && (
            <p role="alert" className="mt-1 text-[11px] text-red">
              {translateError(failed, t)}
            </p>
          )}
        </div>
        {variant !== "live" && button}
      </div>
      {/* Place the meeting download button at bottom right. */}
      {variant === "live" && <div className="mt-3 flex justify-end">{button}</div>}
    </div>
  );
}
