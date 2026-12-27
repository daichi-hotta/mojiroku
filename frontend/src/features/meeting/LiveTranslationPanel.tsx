// Right-side live translation panel.
import { useEffect, useRef, useState } from "react";
import { translateError, useI18n } from "@/i18n";
import { Button, ProgressBar } from "@/components/ui";
import { CpuIcon, XIcon } from "@/components/icons";
import type { TranslationTarget } from "@/lib/liveTranslation";
import type { useLiveTranslation } from "@/lib/useLiveTranslation";
import type { ModelDownload } from "@/lib/modelDownloads";
import { Caption } from "./Caption";

export function LiveTranslationPanel({
  translation,
  target,
  setTarget,
  capturing,
  model,
  onDownload,
  onClose,
  sourceLanguage = null,
  supported = true,
  sides = true,
}: {
  translation: ReturnType<typeof useLiveTranslation>;
  target: TranslationTarget;
  setTarget: (target: TranslationTarget) => void;
  capturing: boolean;
  /** Model status pending inventory. */
  model: ModelDownload | undefined;
  onDownload: () => Promise<void>;
  onClose: () => void;
  /** The meeting's transcription language, fixed at start; null when unknown. */
  sourceLanguage?: TranslationTarget | null;
  /** False if this Mac lacks memory. */
  supported?: boolean | null;
  /** The user's own voice on the right, as in the captions beside it. */
  sides?: boolean;
}) {
  const { t } = useI18n();
  const copy = t.meeting.translation;
  const scroll = useRef<HTMLDivElement>(null);
  const [downloadError, setDownloadError] = useState<string | null>(null);
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = scroll.current.scrollHeight;
  }, [translation.rows]);

  const progress = translation.progress;
  const status = translation.starting
    ? copy.preparing
    : progress?.stage === "download"
      ? `${copy.downloading} ${progress.total ? Math.min(100, Math.floor((100 * progress.done) / progress.total)) : 0}%`
      : progress?.stage === "queued"
        ? copy.waiting
        : null;
  // Offer downloads only before translation when the model is absent.
  const sameLanguage =
    sourceLanguage !== null && sourceLanguage === target
      ? copy.sameLanguage(target === "en" ? copy.english : copy.japanese)
      : null;
  const needsModel = supported === true && !translation.enabled && model !== undefined && model.status !== "ready";
  const downloading = model?.status === "downloading";
  const modelError = downloadError ?? model?.error ?? null;

  return (
    <aside aria-label={copy.panelTitle} className="flex w-[400px] shrink-0 flex-col border-l border-line bg-surface">
      <div className="flex items-center gap-2 border-b border-line px-5 pb-2 pt-6">
        <h2 className="text-[11px] font-medium text-muted" style={{ letterSpacing: ".08em" }}>
          {copy.panelTitle}
        </h2>
        <select
          aria-label={copy.target}
          value={target}
          disabled={!capturing || translation.starting || translation.unavailable || translation.historyFull}
          onChange={(e) => {
            const next = e.target.value as TranslationTarget;
            setTarget(next);
            if (translation.enabled) translation.start(next);
          }}
          className="ml-auto rounded-ctl border border-border-2 bg-surface-2 px-2 py-1 text-[12px] text-ink"
        >
          <option value="ja">{copy.intoJapanese}</option>
          <option value="en">{copy.intoEnglish}</option>
        </select>
        <button
          type="button"
          onClick={onClose}
          aria-label={copy.close}
          title={copy.close}
          className="flex h-7 w-7 items-center justify-center rounded-btn text-muted transition-colors hover:bg-hover hover:text-ink"
        >
          <XIcon size={15} />
        </button>
      </div>

      {sameLanguage && (
        // The live captions are already in the target language, so translating changes nothing.
        // Warn only; the user's transcription choice is kept (#195, ADR-0051).
        <p role="status" className="mx-5 mt-3 rounded border border-amber/30 bg-amber/10 px-2 py-1.5 text-[11px] text-amber">
          {sameLanguage}
        </p>
      )}
      {supported === false && !translation.enabled ? (
        <p role="status" className="px-5 pt-3 text-[12px] text-muted">
          {copy.unavailable}
        </p>
      ) : needsModel ? (
        <div className="p-5">
          <div className="rounded-card border border-brand/30 bg-brand/8 px-4 py-3.5">
            <div className="flex items-start gap-3">
              <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-ctl bg-brand/15 text-brand-light">
                <CpuIcon size={16} />
              </span>
              <div className="min-w-0 flex-1">
                <div className="text-[14px] font-semibold text-ink">{copy.needModelTitle}</div>
                <p className="mt-0.5 text-[12px] leading-relaxed text-muted">{copy.needModelBody}</p>
                {downloading && (
                  <ProgressBar className="mt-2" value={model.downloaded_bytes / Math.max(1, model.size_bytes)} />
                )}
                {modelError && (
                  <p role="alert" className="mt-1 text-[11px] text-red">
                    {translateError(modelError, t)}
                  </p>
                )}
              </div>
            </div>
            <div className="mt-3 flex justify-end">
              <button
                onClick={() => {
                  setDownloadError(null);
                  onDownload().catch((e: unknown) => setDownloadError(String(e)));
                }}
                disabled={downloading}
                className="bg-brand-gradient inline-flex h-9 items-center gap-2 rounded-btn px-4 text-[13px] font-medium text-on-brand transition-[filter] hover:brightness-110 disabled:opacity-60"
              >
                {downloading
                  ? `${t.job.stages.download} · ${Math.min(100, Math.floor((model.downloaded_bytes * 100) / Math.max(1, model.size_bytes)))}%`
                  : modelError
                    ? t.common.retry
                    : t.settings.models.fetch}
              </button>
            </div>
          </div>
        </div>
      ) : (
        <>
          {translation.historyFull && (
            <p role="status" className="px-5 pt-3 text-[11px] text-amber">
              {copy.historyFull}
            </p>
          )}
          {translation.enabled && (translation.unavailable || translation.failed || status) && (
            <div role="status" className="px-5 pt-3 text-[11px] text-muted">
              {translation.unavailable ? copy.unavailable : translation.failed ? copy.failed : status}
            </div>
          )}
          {translation.enabled && translation.failed && !translation.unavailable && (
            <div className="px-5 pt-2">
              <Button size="sm" variant="secondary" disabled={!capturing} onClick={() => translation.retry(target)}>
                {copy.retry}
              </Button>
            </div>
          )}
          {translation.skipped > 0 && (
            <p className="mx-5 mt-3 rounded border border-amber/30 bg-amber/10 px-2 py-1.5 text-[11px] text-amber">
              {copy.skipped}
            </p>
          )}
          <div ref={scroll} className="min-h-0 flex-1 overflow-auto px-5 pb-4 pt-4" aria-label={copy.results}>
            {translation.rows.map((row, i) => (
              <Caption
                key={`${row.sourceId}:${row.target}`}
                title={row.sourceText}
                track={sides ? row.track : undefined}
                previous={translation.rows[i - 1]?.track}
                final={!!row.translation && row.committed}
                small
                className="max-w-[88%]"
              >
                {row.translation ??
                  (row.status === "error"
                    ? row.error === "input_too_long"
                      ? copy.tooLong
                      : copy.rowFailed
                    : row.status === "skipped"
                      ? copy.rowSkipped
                      : copy.translating)}
              </Caption>
            ))}
          </div>
        </>
      )}
    </aside>
  );
}
