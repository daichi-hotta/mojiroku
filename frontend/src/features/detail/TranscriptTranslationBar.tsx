// 文字起こしタブの「翻訳」メニューと、その下の状態の行（ADR-0062, #386）。
// 状態と操作は useTranscriptTranslation が持つ。ここは view を見せて操作を呼ぶだけ。
import type { ReactNode } from "react";
import { translateError, useI18n } from "@/i18n";
import { Button, MoreMenu, ProgressBar, type MoreMenuItem } from "@/components/ui";
import { formatModelBytes } from "@/lib/modelStorage";
import type { useTranscriptTranslation } from "@/lib/useTranscriptTranslation";
import type { Segment } from "@/lib/types";

export function TranscriptTranslationBar({
  translation,
  language,
  segments,
}: {
  translation: ReturnType<typeof useTranscriptTranslation>;
  language: string | null;
  segments: readonly Segment[];
}) {
  const { t } = useI18n();
  const copy = t.detail.transcriptTranslation;
  const { supported, target, view } = translation;
  // メモリ 16GB 未満の Mac では 2 つの言語を選べず、その理由をメニューの中に出す。
  // 文字起こしの言語でない方を先に出す（ADR-0062）。会議は両方の言語を含みうるので、どちらも選べる（ADR-0061）。
  const ja: MoreMenuItem = { label: copy.intoJapanese, onSelect: () => translation.choose("ja"), checked: target === "ja", disabled: !supported };
  const en: MoreMenuItem = { label: copy.intoEnglish, onSelect: () => translation.choose("en"), checked: target === "en", disabled: !supported };
  const items: MoreMenuItem[] = [
    ...(language === "ja" ? [en, ja] : [ja, en]),
    { label: copy.original, onSelect: () => translation.choose(null), checked: target === null },
    ...(supported ? [] : [{ label: copy.unavailable, onSelect: () => {}, disabled: true }]),
  ];
  const stop = (
    <Button size="sm" onClick={translation.stop}>
      {copy.stop}
    </Button>
  );
  let bar: ReactNode = null;
  if (view.kind === "modelMissing" && supported) {
    bar = (
      <>
        <span>{copy.modelMissing(formatModelBytes(view.sizeBytes))}</span>
        <Button size="sm" variant="primary" onClick={translation.download}>
          {copy.download}
        </Button>
        {view.error && (
          <span role="alert" className="text-red">
            {translateError(view.error, t)}
          </span>
        )}
      </>
    );
  } else if (view.kind === "complete" && target && !segments.some((s) => translation.translationOf(s) !== null)) {
    // どの行にも原文と違う訳が無い＝もうその言語。長いジョブの後に何も変わらないままにしない。
    bar = <span>{target === "ja" ? copy.alreadyJapanese : copy.alreadyEnglish}</span>;
  } else if (view.kind === "downloading") {
    bar = (
      <>
        <span>{copy.downloading}</span>
        <ProgressBar className="w-40" value={view.done / Math.max(1, view.total)} />
      </>
    );
  } else if (view.kind === "waiting") {
    bar = (
      <>
        <span>{copy.waiting}</span>
        {stop}
      </>
    );
  } else if (view.kind === "running") {
    bar = (
      <>
        <span className="tnum">{copy.running(view.done, view.total)}</span>
        {stop}
      </>
    );
  } else if (view.kind === "incomplete") {
    bar = (
      <>
        <span>{copy.incomplete(view.missing)}</span>
        <Button size="sm" onClick={translation.start}>
          {copy.translateRest}
        </Button>
      </>
    );
  } else if (view.kind === "failed") {
    bar = (
      <>
        <span role="alert" className="text-red">
          {translateError(view.error, t)}
        </span>
        <Button size="sm" onClick={translation.start}>
          {t.common.retry}
        </Button>
      </>
    );
  }
  return (
    <div className="mb-2 flex flex-col gap-2">
      <div className="flex items-center justify-end gap-2">
        <MoreMenu items={items} label={copy.menu} width={240}>
          {copy.menu}
        </MoreMenu>
      </div>
      {bar && (
        <div role="status" aria-label={copy.menu} className="flex flex-wrap items-center gap-3 rounded-ctl border border-border-2 bg-surface-2 px-3 py-2 text-[12px] text-sub">
          {bar}
        </div>
      )}
    </div>
  );
}
