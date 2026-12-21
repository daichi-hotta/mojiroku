// 初回のモデル準備（#112）。文字起こしモデル（turbo）と無音検出（Silero VAD）が手元に無いとき、
// その場で取得できるようにする。モデル名とサイズは設定 › AIモデル にだけ出す。
//
// 以前は最初の文字起こしが黙ってダウンロードを始め、会議モードはモデルが無いとライブ文字起こしを
// 出さないまま「話し始めると表示されます」と言い続けていた（live_stt.rs はモデルが無いと静かに終わる）。
import { useState } from "react";
import { translateError, useI18n } from "@/i18n";
import { cx } from "@/lib/cx";
import {
  LIVE_MODEL_FILE,
  VAD_MODEL_FILE,
  startModelDownload,
  useModelDownloads,
  type ModelDownload,
} from "@/lib/modelDownloads";
import { ProgressBar } from "@/components/ui";
import { CpuIcon } from "@/components/icons";

const SETUP_FILES = [LIVE_MODEL_FILE, VAD_MODEL_FILE] as const;

/**
 * ライブ文字起こし（と既定の文字起こし）に要るモデルが揃っているか。
 * 一覧がまだ届いていない間は null（その間は何も出さない。準備済みの人に一瞬カードが見えないように）。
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
  /** home: 初回の案内 / meeting: 会議を始める前 / live: 録音中にモデルが無いと分かったとき */
  variant: "home" | "meeting" | "live";
  className?: string;
}) {
  const { t } = useI18n();
  const { ready, models } = useLiveModels();
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (ready !== false) return null;
  const copy = t.setup[variant];
  // モデル名は出さない（2026-12 の UI 見直し）。足りないものをまとめて 1 つのボタンで取る。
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
      {/* 会議中のカードは、取得ボタンを右下に置く（文を読んでから押す）。 */}
      {variant === "live" && <div className="mt-3 flex justify-end">{button}</div>}
    </div>
  );
}
