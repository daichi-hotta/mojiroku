// Minutes and summary generation modal.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { getSettings, summarize, useSummarizeProgress } from "@/lib/tauri";
import type { Progress, Settings, Summary, Transcript } from "@/lib/types";
import { useApp } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { recordingChanged } from "@/lib/minutesFolder";
import { Button, Modal, ModalHeader, ProgressBar } from "@/components/ui";
import { CheckIcon, LayersIcon, MessageIcon } from "@/components/icons";

const PROVIDER_LABEL: Record<Settings["provider"], string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
};

const TEMPLATE_ICON: Record<string, ReactNode> = {
  minutes: <LayersIcon size={17} />,
  summary: <MessageIcon size={17} />,
  action_items: <CheckIcon size={17} />,
};

/**
 * Generate minutes, summaries or action items.
 *
 * Use the template selected at the entry point.
 */
export function TemplateModal({
  open,
  onClose,
  recordingId,
  transcript,
  onCreated,
  presetTemplate = "minutes",
  replaces = false,
  customName,
}: {
  open: boolean;
  onClose: () => void;
  recordingId: string;
  transcript: Transcript;
  onCreated: (summary: Summary) => void;
  presetTemplate?: string;
  /** Generation will replace an existing result for this template. */
  replaces?: boolean;
  /** Custom template name (#324). */
  customName?: string;
}) {
  const { toast } = useApp();
  const { t } = useI18n();
  const tm = t.detail.templateModal;
  const templateId = presetTemplate;
  // Read the engine from settings.json.
  const [engine, setEngine] = useState<Settings["engine"] | null>(null);
  const [provider, setProvider] = useState<Settings["provider"]>("anthropic");
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const startedRef = useRef(false);
  // Wait for settings from this opening.
  const loadedRef = useRef(false);

  // Reload settings whenever the dialog opens.
  useEffect(() => {
    if (!open) return;
    startedRef.current = false;
    loadedRef.current = false;
    setEngine(null);
    setError(null);
    let active = true;
    getSettings()
      .then((s) => {
        if (!active) return;
        setProvider(s.provider);
        loadedRef.current = true;
        setEngine(s.engine);
      })
      .catch(() => {
        // Require confirmation if settings are unavailable.
        if (active) {
          loadedRef.current = true;
          setEngine("cloud");
        }
      });
    return () => {
      active = false;
    };
  }, [open]);

  useSummarizeProgress((p) => {
    if (p.recording_id === recordingId) setProgress(p);
  });

  const handleClose = () => {
    if (busy) return; // Stay open during generation.
    setProgress(null);
    onClose();
  };

  const generate = async () => {
    startedRef.current = true;
    setBusy(true);
    setError(null);
    setProgress(null);
    try {
      const summary = await summarize(transcript, recordingId, templateId);
      onCreated(summary);
      recordingChanged(recordingId, true);
      toast(tm.created, "success");
      setProgress(null);
      onClose(); // Close directly on success.
    } catch (e) {
      setError(translateError(e, t));
    } finally {
      setBusy(false);
    }
  };

  // Start local generation once. Retry manually after errors.
  useEffect(() => {
    if (open && loadedRef.current && shouldAutoStart(engine, replaces) && !startedRef.current) {
      void generate();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, engine, replaces]);

  const isCloud = engine === "cloud";
  const engineLabel = isCloud ? tm.engineCloud(PROVIDER_LABEL[provider]) : tm.engineLocal;
  const pct = progress && progress.total ? Math.round((progress.done / progress.total) * 100) : 0;
  const progressLabel =
    progress?.stage === "queued"
      ? tm.progressQueued
      : progress?.stage === "download_llm"
        ? tm.progressDownload(pct)
        : tm.progressGenerating(engineLabel);
  const progressValue =
    progress && progress.total ? progress.done / progress.total : progress ? 0.5 : 0.08;
  const label = templateLabelFor(templateId, tm.templates, customName);

  return (
    <Modal open={open} onClose={handleClose} width={420}>
      <ModalHeader
        title={
          <span className="flex items-center gap-2.5">
            <span className="flex h-8 w-8 items-center justify-center rounded-ctl bg-brand/15 text-brand-light">
              {TEMPLATE_ICON[templateId] ?? <LayersIcon size={17} />}
            </span>
            <span className="flex flex-col">
              <span>{tm.titleFor(label.title, customName !== undefined)}</span>
              <span className="text-[12px] font-normal text-muted">{label.desc}</span>
            </span>
          </span>
        }
        onClose={handleClose}
      />

      <div className="px-5 py-4">
        {isCloud ? (
          <div className="rounded-ctl border border-amber/30 bg-amber/10 px-3 py-2.5">
            <div className="flex items-center gap-2">
              <span className="h-2 w-2 shrink-0 rounded-full bg-amber" />
              <span className="text-[13px] font-semibold text-ink">
                {tm.cloudBadge(PROVIDER_LABEL[provider])}
              </span>
            </div>
            <p className="mt-1.5 text-[12px] text-amber">{tm.cloudWarn(PROVIDER_LABEL[provider])}</p>
          </div>
        ) : (
          <div className="flex items-center gap-2 text-[12px] text-muted">
            <span className="h-2 w-2 shrink-0 rounded-full bg-green" />
            {tm.localBadge} · {tm.localNote}
          </div>
        )}

        {busy && (
          <div className="mt-4">
            <div className="mb-1.5 text-[12px] text-sub">{progressLabel}</div>
            <ProgressBar value={progressValue} tone="green" />
          </div>
        )}
        {error && !busy && (
          <p role="alert" className="mt-4 rounded-ctl border border-red/40 bg-red/8 px-3 py-2 text-[13px] text-red-light">
            {error}
          </p>
        )}
        {replaces && !busy && !error && (
          <p className="mt-3 text-[13px] text-body">{tm.replaceNote(label.title, customName !== undefined)}</p>
        )}
        <p className="mt-3 text-[11px] text-faint">{tm.engineHint}</p>
      </div>

      {engine !== null && (!shouldAutoStart(engine, replaces) || error) && !busy && (
        <div className="flex justify-end gap-2 border-t border-border px-5 py-3.5">
          <Button variant="secondary" size="sm" onClick={handleClose}>
            {t.common.cancel}
          </Button>
          <Button variant="primary" size="sm" onClick={() => void generate()}>
            {error
              ? t.common.retry
              : isCloud
                ? tm.sendAndGenerate(PROVIDER_LABEL[provider])
                : t.detail.regenerate}
          </Button>
        </div>
      )}
    </Modal>
  );
}

/**
 * Start automatically only for new local results. Unknown and cloud engines require explicit consent.
 */
export function shouldAutoStart(engine: Settings["engine"] | null, replaces: boolean): boolean {
  return engine === "local" && !replaces;
}

type TemplateCopy = Record<"minutes" | "summary" | "actionItems", { title: string; desc: string }>;

export function templateLabelFor(id: string, copy: TemplateCopy, customName?: string) {
  if (customName !== undefined) return { title: customName, desc: "" };
  if (id === "summary") return copy.summary;
  if (id === "action_items") return copy.actionItems;
  return copy.minutes;
}
