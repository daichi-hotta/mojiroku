// 文字起こしタブの「翻訳」メニューと、その下の状態の行（ADR-0062, #386）。
// 状態と操作は useTranscriptTranslation が持つ。ここは view を見せて操作を呼ぶだけ。
import type { ReactNode } from "react";
import { translateError, useI18n } from "@/i18n";
import { Button, MoreMenu, ProgressBar, type MoreMenuItem } from "@/components/ui";
import { formatModelBytes } from "@/lib/modelStorage";
import type { TranslationTarget } from "@/lib/liveTranslation";
import { runningPercent } from "@/lib/transcriptTranslation";
import type { useTranscriptTranslation } from "@/lib/useTranscriptTranslation";
import type { Segment } from "@/lib/types";

type Copy = ReturnType<typeof useI18n>["t"]["detail"]["transcriptTranslation"];

/**
 * 「翻訳」メニューの 3 つの選択肢。1 つだけを選ぶ（menuitemradio）。いまの選択を押してもメニューを閉じるだけ（Issue #390）。
 * メモリの確認が「足りない」と答えたときだけ、言語を選べずその理由を出す。答えの前は選べないだけで、理由は出さない。
 * 文字起こしの言語でない方を先に出す（ADR-0062）。会議は両方の言語を含みうるので、どちらも選べる（ADR-0061）。
 */
export function translateMenuItems(
  copy: Copy,
  { supported, target, choose }: { supported: boolean | null; target: TranslationTarget | null; choose: (target: TranslationTarget | null) => void },
  language: string | null,
): MoreMenuItem[] {
  const item = (label: string, value: TranslationTarget | null, disabled = false): MoreMenuItem => ({
    label, selected: target === value, disabled, onSelect: () => { if (target !== value) choose(value); },
  });
  const ja = item(copy.intoJapanese, "ja", supported !== true);
  const en = item(copy.intoEnglish, "en", supported !== true);
  return [
    ...(language === "ja" ? [en, ja] : [ja, en]),
    item(copy.original, null),
    ...(supported === false ? [{ label: copy.unavailable, onSelect: () => {}, disabled: true }] : []),
  ];
}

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
  const items = translateMenuItems(copy, translation, language);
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
        <span className="tnum">{copy.running(runningPercent(view.done, view.total))}</span>
        {stop}
      </>
    );
  } else if (view.kind === "incomplete") {
    bar = (
      <>
        {/* 出すかどうかは保存の数（untranslated）で決め、数は画面の行から数える（Issue #390）。 */}
        <span>{copy.incomplete(translation.missing)}</span>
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
