// 共有メニュー: コピー / AIに聞く / ファイルに書き出す（形式は横のメニュー）/ 送る（つないだ先だけ）。
// すべてユーザー操作起点のコピー / ブラウザ起動。自動送信なし。
import { useRef, useState, type ReactNode } from "react";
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
  exportRecordingAudio,
  exportTextFile,
  exportToNotion,
  exportToSlack,
  hasSecret,
  recordingAudioExports,
  type AudioExportKind,
  type AudioExports,
} from "@/lib/tauri";
import { printMeetingPdf } from "@/lib/print";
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

/** メニューの 1 行。右に薄い補足（拡張子など）や矢印を出せる。 */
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
  /** ラベルの下の小さな一行（送る中身の説明など）。 */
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
          <span className="truncate">{label}</span>
          <span className="text-[11px] leading-snug text-dim">{sub}</span>
        </span>
      ) : (
        <span className="min-w-0 flex-1 truncate">{label}</span>
      )}
      {hint && <span className="shrink-0 font-mono text-[11px] text-dim">{hint}</span>}
      {trailing}
    </button>
  );
}

const Divider = () => <div className="mx-1 my-1.5 h-px bg-border-3" />;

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
  /** 詳細画面が読んだ自分のテンプレート一覧（見出しに今の名前を使う。null = 読めなかった）。 */
  customTemplates?: CustomTemplate[] | null;
}) {
  const { toast, navigate } = useApp();
  const { t, lang } = useI18n();
  // Notion 送信中フラグ。ポップオーバーは close で unmount されるが、SharePopover 自体は
  // マウントされ続けるため、送信の await 中に再オープン→再クリックで二重作成され得る。それを防ぐ。
  const notionSending = useRef(false);
  // Slack 送信中フラグ（同上。二重投稿を防ぐ）。
  const slackSending = useRef(false);
  const [exportOpen, setExportOpen] = useState(false);
  // つないだ書き出し先（null = 読めなかった）。開くたびに読み直す。
  const [links, setLinks] = useState<{ notion: boolean | null; slack: boolean | null }>({
    notion: null,
    slack: null,
  });
  // 書き出せる音声（null = 読み込み中、"error" = 読めなかった）。開くたびに読み直す。
  const [audio, setAudio] = useState<AudioExports | null | "error">(null);
  // 音声の書き出し中フラグ（長いミックスの最中の二度押しを無視する）。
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
    recording: t.detail.share.audioRecording,
    mixed: t.detail.share.audioMixed,
    mic: t.detail.share.audioMic,
    system: t.detail.share.audioSystem,
  };

  const doExportAudio = async (close: () => void, kind: AudioExportKind) => {
    // 先に閉じる（長いミックスの後で、開き直したメニューを閉じてしまわないように）。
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

  // 保存ダイアログ（Rust 側で開く）→ 実ファイル書き出し。キャンセル時は何もしない。
  const doExport = async (
    close: () => void,
    content: string,
    ext: string,
    filterName: string,
  ) => {
    try {
      const saved = await exportTextFile(
        `${exportBaseName(detail)}.${ext}`,
        ext,
        filterName,
        content,
      );
      if (saved) toast(t.detail.share.exported, "success");
    } catch (e) {
      toast(t.detail.share.exportFailed(translateError(e, t)), "error");
    } finally {
      close();
    }
  };

  // Notion へ送信（要約 + 文字起こしをページ化）。ポップオーバーは即閉じて二重送信を防ぐ。
  // 未設定（トークン/親ページ）の場合はコマンドが設定誘導メッセージを返すので toast で案内。
  const doNotion = async (close: () => void) => {
    if (notionSending.current) return; // 送信中の再入を無視（二重ページ作成を防ぐ）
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

  // Slack へ投稿（要約のみ。文字起こしは送らない）。要約が無ければコマンドが誘導メッセージを返す。
  const doSlack = async (close: () => void) => {
    if (slackSending.current) return; // 送信中の再入を無視（二重投稿を防ぐ）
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
      return <Row label={t.detail.share.audioRecording} hint=".wav" sub={reason} disabled onClick={() => {}} />;
    }
    return audio.kinds.map((kind) => (
      <Row key={kind} label={audioLabel[kind]} hint=".wav" onClick={() => doExportAudio(close, kind)} />
    ));
  };
  // 文字起こしも要約もまだない録音は、音声の書き出しだけを出す。
  const textlessMenu = (close: () => void) => (
    <div role="menu" aria-label={t.detail.share.secExport}>
      <Sec>{t.detail.share.secExport}</Sec>
      {audioRows(close)}
    </div>
  );

  // 「議事録」は minutes テンプレ、「要約だけ」は summary テンプレの結果だけを使う。
  // summaries[0] は生成順依存なので、ラベルと中身がずれないよう id で引く。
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
          {/* 詳細画面で作れるのは議事録だけ。前に作った要約がある録音にだけ出す。 */}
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
              // 書き出しの形式は横に出す小さなメニュー（共有メニューの左側）。
              <div
                role="menu"
                aria-label={t.detail.share.secExport}
                className="absolute right-full top-0 mr-2 w-[180px] rounded-card border border-border-3 bg-popover p-1.5 shadow-pop"
              >
                <Row
                  label={t.detail.share.fmtMarkdown}
                  hint=".md"
                  onClick={() => doExport(close, obsidianMarkdown(detail, lang, customTemplates), "md", t.detail.share.fmtMarkdown)}
                />
                <Row
                  label={t.detail.share.fmtText}
                  hint=".txt"
                  onClick={() => doExport(close, notesPlain(detail, lang, customTemplates), "txt", t.detail.share.fmtText)}
                />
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
                {audioRows(close)}
              </div>
            )}
          </div>

          <Divider />
          <Sec>{t.detail.share.secSend}</Sec>
          {/* つないだ先だけ出す（読めなかったときは出しておく。押せば未設定の案内が返る）。 */}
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
