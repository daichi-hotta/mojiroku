// Share via clipboard, AI or file.
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  aiPrompt,
  copyText,
  exportBaseName,
  obsidianMarkdown,
  openInAi,
  summaryMarkdown,
  transcriptMarkdown,
  notesPlain,
  transcriptSrt,
  type AiProvider,
} from "@/lib/share";
import {
  exportDocx,
  exportRecordingAudio,
  exportTextFile,
  exportToNotion,
  exportToSlack,
  hasSecret,
  recordingAudioExports,
  type AudioExportKind,
  type AudioExports,
  getTags,
} from "@/lib/tauri";
import { meetingDocxBody } from "@/lib/docx";
import { meetingHead, printMeetingPdf } from "@/lib/print";
import { findSummary } from "@/lib/templates";
import { useApp, type ToastKind } from "@/lib/app";
import { translateError, useI18n } from "@/i18n";
import { NOTION_TOKEN_KEY, SLACK_WEBHOOK_KEY, type CustomTemplate, type RecordingDetail } from "@/lib/types";
import { cx } from "@/lib/cx";
import { Popover, DropdownCaret } from "@/components/ui";
import {
  ArrowUpRightIcon,
  ChevronDownIcon,
  CopyIcon,
  FileAudioIcon,
  MessageIcon,
  PlusIcon,
  SendIcon,
  SparklesIcon,
} from "@/components/icons";

function Sec({ children }: { children: ReactNode }) {
  return <div className="px-2 pb-1 pt-2 text-[11px] font-medium text-muted">{children}</div>;
}

/** Menu row with a hint or arrow on the right. Long labels wrap: a cut label hides what it does. */
function Row({
  icon,
  label,
  sub,
  hint,
  disabled,
  title,
  onClick,
  trailing,
  active,
}: {
  icon?: ReactNode;
  label: string;
  /** Short description under the label. */
  sub?: string;
  hint?: string;
  disabled?: boolean;
  title?: string;
  onClick: () => void;
  trailing?: ReactNode;
  active?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={title}
      aria-expanded={trailing ? !!active : undefined}
      className={cx(
        "flex w-full items-center gap-2.5 rounded-ctl px-2 py-[7px] text-left text-[13px] text-ink transition-colors hover:bg-hover disabled:opacity-45 disabled:hover:bg-transparent",
        active && "bg-hover",
      )}
    >
      {icon && <span className="flex w-4 shrink-0 justify-center text-muted">{icon}</span>}
      {sub ? (
        <span className="flex min-w-0 flex-1 flex-col">
          <span>{label}</span>
          <span className="text-[11px] leading-snug text-dim">{sub}</span>
        </span>
      ) : (
        <span className="min-w-0 flex-1">{label}</span>
      )}
      {hint && <span className="shrink-0 font-mono text-[11px] text-dim">{hint}</span>}
      {trailing}
    </button>
  );
}

const Divider = () => <div className="mx-1 my-1.5 h-px bg-border-3" />;

/** Menu to the left of its row. It moves up when the window is too short to show all of it. */
function SideMenu({ label, children }: { label: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(0);
  useLayoutEffect(() => {
    const menu = ref.current;
    const row = menu?.parentElement;
    if (!menu || !row) return;
    const place = () =>
      setTop(Math.min(0, window.innerHeight - 8 - menu.offsetHeight - row.getBoundingClientRect().top));
    place();
    // The audio rows arrive later and change the height.
    const resized = new ResizeObserver(place);
    resized.observe(menu);
    window.addEventListener("resize", place);
    return () => {
      resized.disconnect();
      window.removeEventListener("resize", place);
    };
  }, []);
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={label}
      style={{ top }}
      className="absolute right-full mr-2 w-[220px] rounded-card border border-border-3 bg-popover p-1.5 shadow-pop"
    >
      {children}
    </div>
  );
}

/**
 * `textless`: no transcript and no summary yet. The menu then offers only the audio export
 * (a failed or silent recording still has its WAV). `disabled`: nothing to share at all.
 */
export function SharePopover({
  detail,
  disabled = false,
  textless = false,
  customTemplates,
}: {
  detail: RecordingDetail;
  disabled?: boolean;
  textless?: boolean;
  /** Use current custom template names from the detail view. */
  customTemplates?: CustomTemplate[] | null;
}) {
  const { toast, navigate } = useApp();
  const { t, lang } = useI18n();
  // Guard Notion sends across popover closures.
  const notionSending = useRef(false);
  // Guard against duplicate Slack posts.
  const slackSending = useRef(false);
  const [exportOpen, setExportOpen] = useState(false);
  // Null means destinations could not be read.
  const [links, setLinks] = useState<{ notion: boolean | null; slack: boolean | null }>({
    notion: null,
    slack: null,
  });
  // Exportable audio. Null while loading.
  const [audio, setAudio] = useState<AudioExports | null | "error">(null);
  // Block repeat clicks during long mixes.
  const audioExporting = useRef(false);
  const loadLinks = async () => {
    setAudio(null);
    const [n, sl, au] = await Promise.allSettled([
      hasSecret(NOTION_TOKEN_KEY),
      hasSecret(SLACK_WEBHOOK_KEY),
      recordingAudioExports(detail.recording.id),
    ]);
    setLinks({
      notion: n.status === "fulfilled" ? n.value : null,
      slack: sl.status === "fulfilled" ? sl.value : null,
    });
    setAudio(au.status === "fulfilled" ? au.value : "error");
  };
  const audioLabel: Record<AudioExportKind, string> = {
    recording: t.detail.share.audioFile,
    mixed: t.detail.share.audioMixed,
    mic: t.detail.share.audioMic,
    system: t.detail.share.audioSystem,
  };

  const doExportAudio = async (close: () => void, kind: AudioExportKind) => {
    // Close before mixing so a reopened menu stays open.
    close();
    if (audioExporting.current) {
      toast(t.detail.share.audioExporting, "info");
      return;
    }
    audioExporting.current = true;
    try {
      const suffix = kind === "mic" || kind === "system" ? `-${kind}` : "";
      const saved = await exportRecordingAudio(
        detail.recording.id,
        kind,
        `${exportBaseName(detail)}${suffix}.wav`,
      );
      if (saved) toast(t.detail.share.exported, "success");
    } catch (e) {
      toast(t.detail.share.exportFailed(translateError(e, t)), "error");
    } finally {
      audioExporting.current = false;
    }
  };

  const doCopy = async (
    close: () => void,
    text: string,
    msg: string = t.detail.share.copied,
    kind: ToastKind = "success",
  ) => {
    try {
      await copyText(text);
      toast(msg, kind);
    } catch (e) {
      toast(t.detail.share.copyFailed(translateError(e, t)), "error");
    } finally {
      close();
    }
  };

  // Rust opens the save dialog and writes the file.
  const doSave = async (close: () => void, save: () => Promise<boolean>) => {
    try {
      if (await save()) toast(t.detail.share.exported, "success");
    } catch (e) {
      toast(t.detail.share.exportFailed(translateError(e, t)), "error");
    } finally {
      close();
    }
  };
  const doExport = (close: () => void, content: string, ext: string, filterName: string) =>
    doSave(close, () => exportTextFile(`${exportBaseName(detail)}.${ext}`, ext, filterName, content));
  const doExportMarkdown = (close: () => void) =>
    doSave(close, async () => {
      const content = obsidianMarkdown(detail, lang, customTemplates, await getTags(detail.recording.id));
      return exportTextFile(`${exportBaseName(detail)}.md`, "md", t.detail.share.fmtMarkdown, content);
    });
  const doExportWord = (close: () => void) =>
    doSave(close, () => {
      const body = meetingDocxBody(detail, lang, customTemplates);
      return exportDocx(`${exportBaseName(detail)}.docx`, body, meetingHead(detail, lang).title, lang);
    });

  // Send summaries and transcript to a Notion page.
  const doNotion = async (close: () => void) => {
    if (notionSending.current) return; // Prevent duplicate pages.
    notionSending.current = true;
    close();
    toast(t.detail.share.notionSending, "info");
    try {
      const url = await exportToNotion(detail.recording.id);
      toast(t.detail.share.notionSent, "success");
      if (url) void openUrl(url).catch(() => {});
    } catch (e) {
      toast(t.detail.share.notionFailed(translateError(e, t)), "error");
    } finally {
      notionSending.current = false;
    }
  };

  // Post summaries only to Slack.
  const doSlack = async (close: () => void) => {
    if (slackSending.current) return; // Prevent duplicate posts.
    slackSending.current = true;
    close();
    toast(t.detail.share.slackSending, "info");
    try {
      await exportToSlack(detail.recording.id);
      toast(t.detail.share.slackSent, "success");
    } catch (e) {
      toast(t.detail.share.slackFailed(translateError(e, t)), "error");
    } finally {
      slackSending.current = false;
    }
  };

  const openAi = async (close: () => void, provider: AiProvider) => {
    try {
      await openInAi(provider, aiPrompt(detail, lang));
      toast(t.detail.share.aiOpened, "success");
    } catch (e) {
      toast(t.detail.share.aiOpenFailed(translateError(e, t)), "error");
    } finally {
      close();
    }
  };

  const audioRows = (close: () => void) => {
    if (audio === null || audio === "error" || audio.kinds.length === 0) {
      const reason =
        audio === null
          ? t.detail.share.audioLoading
          : audio === "error"
            ? t.detail.share.audioLookupFailed
            : audio.notWav
              ? t.detail.share.audioNotWav
              : t.detail.share.audioMissing;
      return <Row label={t.detail.share.audioFile} hint=".wav" sub={reason} disabled onClick={() => {}} />;
    }
    return audio.kinds.map((kind) => (
      <Row key={kind} label={audioLabel[kind]} hint=".wav" onClick={() => doExportAudio(close, kind)} />
    ));
  };
  // Allow audio export before transcription or summarization.
  const textlessMenu = (close: () => void) => (
    <div role="menu" aria-label={t.detail.share.secExportAudio}>
      <Sec>{t.detail.share.secExportAudio}</Sec>
      {audioRows(close)}
    </div>
  );

  // Use the corresponding template for minutes and summary only.
  const minutesRow = findSummary(detail.summaries, "minutes");
  const summaryRow = findSummary(detail.summaries, "summary");

  return (
    <Popover
      width={248}
      trigger={({ open, toggle }) => (
        <button
          onClick={() => {
            if (!open) void loadLinks();
            setExportOpen(false);
            toggle();
          }}
          disabled={disabled}
          title={disabled ? t.detail.needsTranscript : undefined}
          aria-haspopup="menu"
          aria-expanded={open}
          className="inline-flex h-8 items-center gap-1.5 rounded-ctl border border-border-3 bg-surface-2 px-3 text-[12px] font-medium text-body transition-colors hover:bg-hover disabled:cursor-not-allowed disabled:opacity-45"
        >
          <ArrowUpRightIcon size={13} />
          {t.detail.share.button}
          <DropdownCaret />
        </button>
      )}
    >
      {(close) => textless ? textlessMenu(close) : (
        <div>
          <Sec>{t.detail.share.secCopy}</Sec>
          {/* Allow existing summaries alongside newly generated minutes. */}
          {summaryRow && (
            <Row
              icon={<CopyIcon size={13} />}
              label={t.detail.share.copySummary}
              onClick={() => doCopy(close, summaryMarkdown(summaryRow))}
            />
          )}
          <Row
            icon={<CopyIcon size={13} />}
            label={t.detail.share.copyMinutes}
            disabled={!minutesRow}
            title={minutesRow ? undefined : t.detail.share.needMinutes}
            onClick={() => minutesRow && doCopy(close, summaryMarkdown(minutesRow))}
          />
          <Row
            icon={<CopyIcon size={13} />}
            label={t.detail.share.transcript}
            onClick={() =>
              doCopy(close, transcriptMarkdown(detail, lang, { withSpeakers: true, withTimestamps: true }))
            }
          />

          <Divider />
          <Sec>{t.detail.share.secAi}</Sec>
          <Row icon={<SparklesIcon size={13} />} label={t.detail.share.chatgpt} onClick={() => openAi(close, "chatgpt")} />
          <Row icon={<SparklesIcon size={13} />} label={t.detail.share.claude} onClick={() => openAi(close, "claude")} />

          <Divider />
          <div className="relative">
            <Row
              icon={<FileAudioIcon size={13} />}
              label={t.detail.share.secExport}
              active={exportOpen}
              onClick={() => setExportOpen((o) => !o)}
              trailing={<ChevronDownIcon size={13} className="-rotate-90 text-dim" />}
            />
            {exportOpen && (
              <SideMenu label={t.detail.share.secExport}>
                <Sec>{t.detail.share.secDocument}</Sec>
                <Row
                  label={t.detail.share.fmtMarkdown}
                  hint=".md"
                  onClick={() => doExportMarkdown(close)}
                />
                <Row
                  label={t.detail.share.fmtText}
                  hint=".txt"
                  onClick={() => doExport(close, notesPlain(detail, lang, customTemplates), "txt", t.detail.share.fmtText)}
                />
                <Row label={t.detail.share.fmtWord} hint=".docx" onClick={() => doExportWord(close)} />
                <Row
                  label={t.detail.share.fmtSrt}
                  hint=".srt"
                  onClick={() => doExport(close, transcriptSrt(detail, lang), "srt", t.detail.share.fmtSrt)}
                />
                <Row
                  label={t.detail.share.fmtPdf}
                  sub={t.detail.share.pdfHint}
                  onClick={() => {
                    try {
                      printMeetingPdf(detail, lang, customTemplates);
                    } catch (e) {
                      toast(t.detail.share.pdfFailed(translateError(e, t)), "error");
                    }
                    close();
                  }}
                />
                <Divider />
                <Sec>{t.detail.share.secAudio}</Sec>
                {audioRows(close)}
              </SideMenu>
            )}
          </div>

          <Divider />
          <Sec>{t.detail.share.secSend}</Sec>
          {/* Show connected targets unless connection status is unknown. */}
          {links.notion !== false && (
            <Row
              icon={<SendIcon size={13} />}
              label={t.detail.share.notionTitle}
              sub={t.detail.share.notionSub}
              onClick={() => doNotion(close)}
            />
          )}
          {links.slack !== false && (
            <Row
              icon={<MessageIcon size={13} />}
              label={t.detail.share.slackTitle}
              sub={t.detail.share.slackSub}
              onClick={() => doSlack(close)}
            />
          )}
          {links.notion === false && links.slack === false && (
            <Row
              icon={<PlusIcon size={13} />}
              label={t.detail.share.connect}
              onClick={() => {
                close();
                navigate({ view: "settings", section: "integrations" });
              }}
            />
          )}
          <Divider />
          <p className="px-2 pb-0.5 pt-0.5 text-[11px] leading-snug text-dim">{t.detail.share.privacyFooter}</p>
        </div>
      )}
    </Popover>
  );
}
