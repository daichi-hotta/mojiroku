// Pure parts of the dictation history (ADR-0072).
import type { Dictation, Lang } from "@/lib/types";
import { formatDay } from "@/lib/types";

/** Neighbours of the same day under one heading. */
export function byDay(items: Dictation[], lang: Lang): { day: string; items: Dictation[] }[] {
  const days: { day: string; items: Dictation[] }[] = [];
  for (const item of items) {
    const day = formatDay(item.created_at, lang);
    const last = days[days.length - 1];
    if (last?.day === day) last.items.push(item);
    else days.push({ day, items: [item] });
  }
  return days;
}

/** Put a fresh first page above the older entries that were already loaded. */
export function withFirstPage(first: Dictation[], loaded: Dictation[], pageSize: number): Dictation[] {
  if (first.length < pageSize) return first;
  const joint = loaded.findIndex((d) => d.id === first[first.length - 1].id);
  return joint < 0 ? first : [...first, ...loaded.slice(joint + 1)];
}

/** The entries that a search found, and those with unfinished work, each in its place. */
export function withOpen(found: Dictation[], open: Dictation[]): Dictation[] {
  const missing = open.filter((d) => !found.some((f) => f.id === d.id));
  if (missing.length === 0) return found;
  const place = (d: Dictation) => d.created_at + d.id;
  return [...found, ...missing].sort((a, b) => (place(a) < place(b) ? 1 : -1));
}

const wordsOf = (text: string) =>
  Array.from(new Intl.Segmenter(undefined, { granularity: "word" }).segment(text), (s) => s.segment);

/** The second text in pieces, each with whether its words are missing in the first text. */
export function markNewWords(before: string, after: string): { text: string; isNew: boolean }[] {
  const a = wordsOf(before);
  const b = wordsOf(after);
  // common[i][j]: the longest common sequence of the words from a[i] and from b[j] on.
  const width = b.length + 1;
  const common = new Uint16Array((a.length + 1) * width);
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      common[i * width + j] =
        a[i] === b[j]
          ? common[(i + 1) * width + j + 1] + 1
          : Math.max(common[(i + 1) * width + j], common[i * width + j + 1]);
    }
  }
  const pieces: { text: string; isNew: boolean }[] = [];
  const add = (text: string, isNew: boolean) => {
    const last = pieces[pieces.length - 1];
    if (last?.isNew === isNew) last.text += text;
    else pieces.push({ text, isNew });
  };
  // A new comma or space is marked only between two new words.
  let gap = "";
  let i = 0;
  for (let j = 0; j < b.length; ) {
    const isCommon = i < a.length && a[i] === b[j];
    if (!isCommon && i < a.length && common[(i + 1) * width + j] >= common[i * width + j + 1]) {
      i++;
    } else if (!isCommon && !/[\p{L}\p{N}]/u.test(b[j])) {
      gap += b[j++];
    } else {
      if (gap) add(gap, !isCommon && !!pieces[pieces.length - 1]?.isNew);
      gap = "";
      add(b[j++], !isCommon);
      if (isCommon) i++;
    }
  }
  if (gap) add(gap, false);
  return pieces;
}

const MOST_TERMS = 3;
const LONGEST_TERM = 30;
/** A Latin word such as "Node.js", or in Japanese what stands together without hiragana: 「生成AI」. */
const TERM =
  /(?:[\p{Script=Han}\p{Script=Katakana}ー々]|[\p{Script=Latin}\p{N}]+(?:[.'-][\p{Script=Latin}\p{N}]+)*)+/gu;
const JAPANESE = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u;
/** 「4時」, 「三人」, "2026" */
const NUMBER = /^[\p{N}〇一二三四五六七八九十百千万]+[時分秒日月年週人個回本枚階番円]*$/u;

/** The words that a correction by hand brought in and that Whisper could learn as terms. None if the
 *  text was rewritten rather than corrected. */
export function newTerms(before: string, after: string, known: string[]): string[] {
  const isNew: boolean[] = [];
  for (const piece of markNewWords(before, after)) {
    for (let i = 0; i < piece.text.length; i++) isNew.push(piece.isNew);
  }
  const isJapanese = JAPANESE.test(after);
  const found: { text: string; end: number }[] = [];
  for (const { 0: text, index } of after.matchAll(TERM)) {
    const end = index + text.length;
    if (!isNew.slice(index, end).includes(true)) continue;
    // In an English text only a name can be told from an everyday word. The first word of a sentence always
    // has a capital letter.
    const startsSentence = /(^|[.!?])\s*$/.test(after.slice(0, index));
    if (!isJapanese && !/[\p{Lu}\p{N}]/u.test(startsSentence ? text.slice(1) : text)) continue;
    const last = found[found.length - 1];
    // "Claude Code" is one term.
    if (last && after.slice(last.end, index) === " ") {
      last.text += ` ${text}`;
      last.end = end;
    } else found.push({ text, end });
  }
  const terms = [...new Set(found.map((f) => f.text))].filter(
    (term) => term.length > 1 && term.length <= LONGEST_TERM && !NUMBER.test(term) && !known.includes(term),
  );
  return terms.length > MOST_TERMS ? [] : terms;
}
