// Pure parts of the dictation history (ADR-0072).
import type { Dictation, Lang } from "@/lib/types";
import { placesOf } from "@/lib/find";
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
/** What stands together without a space or hiragana: "Node.js", 「工程表」, 「生成AI」. */
const RUN =
  /(?:[\p{Script=Han}\p{Script=Katakana}ー]|[\p{Script=Latin}\p{N}]+(?:[.'’-][\p{Script=Latin}\p{N}]+)*)+/gu;
const EAST_ASIAN = /[\p{Script=Han}\p{Script=Katakana}ー]/u;
const HAS_WORD = /[\p{L}\p{N}]/u;
/** 「3」 in 「午後3時」, 「三人」, but not 「千葉」. */
const NUMBER =
  /^\p{N}|^[〇一二三四五六七八九十百千万億]+(?:[時分秒日月年週人個回本枚階番円件社点名台]|$)/u;
const CONTRACTION = /['’](?:m|ll|ve|d|re|t)$/i;
/** Words that have a capital letter only for their place in the sentence. */
const EVERYDAY = /^(?:an?|the|this|that|these|those|i|we|you|he|she|it|they|my|our|your|his|her|its|their|is|are|and|but|or|so|if|in|on|at|for|to|with|please|let|yes|no|not|what|when|where|who|why|how|there|here)$/i;
const SENTENCE_START = /(?:^|\n|[.!?。！？]["'”’)」]*|["“])\s*$/;
const HIRAGANA = /\p{Script=Hiragana}/u;
const HONORIFIC = /(?<=[\p{Script=Han}\p{Script=Katakana}ー])(?:さん|くん|ちゃん)/gu;
const JAPANESE = "[\\p{Script=Han}\\p{Script=Katakana}\\p{Script=Hiragana}ー、。「」『』（）！？・]";
const JAPANESE_START = new RegExp(`^${JAPANESE}`, "u");
const JAPANESE_END = new RegExp(`${JAPANESE}$`, "u");
const TITLE = /\b(?:Dr|Mr|Mrs|Ms|Prof|St)\.\s*$/;
/** Whether what follows this text starts a sentence. */
const startsSentence = (above: string) => SENTENCE_START.test(above) && !TITLE.test(above);

type Span = { start: number; end: number };

/** The corrected part of a run with Japanese in it, in whole words. Words that were right before stay out, as 「明日」
 *  in 「明日田中」, but not "AI" in 「生成AI」 or 「表」 in 「工程表」. */
function newPart(run: Span, words: (Span & { isNew: boolean })[], text: string): Span | null {
  // A word that also has hiragana, such as 「見積もり」, reaches out of the run and is left out.
  const parts = words.filter((w) => w.start >= run.start && w.end <= run.end);
  const first = parts.findIndex((w) => w.isNew);
  if (first < 0) return null;
  const belongs = (w?: (typeof parts)[number]) => {
    if (!w) return false;
    const word = text.slice(w.start, w.end);
    return (w.isNew || word.length === 1 || !EAST_ASIAN.test(word)) && !/^[様氏君]$/.test(word);
  };
  let from = first;
  let to = first;
  while (belongs(parts[from - 1])) from--;
  while (belongs(parts[to + 1])) to++;
  return { start: parts[from].start, end: parts[to].end };
}

/** The new words after "Replace all" (#625). The typed text is judged in a sentence of its own, because a line can have
 *  it inside a longer word. It stands at the start there if all lines have it at a start, where a capital says nothing.
 *  One letter is only a part of a word, so there a line decides. */
export function replacedTerms(edits: { before: string; after: string }[], words: string, typed: string, known: string[]): string[] {
  if (typed.trim().length < 2) {
    return edits.map((e) => newTerms(e.before, e.after, known)).find((terms) => terms.length > 0) ?? [];
  }
  const places = edits.flatMap(({ before }) => {
    const found = placesOf(before, words);
    // The line without the words that were replaced.
    const rest = [...found, [before.length]].map(([start], i) => before.slice(found[i - 1]?.[1] ?? 0, start)).join(" ");
    const isJapanese = HIRAGANA.test(rest.replace(HONORIFIC, "")) || !/\p{Script=Latin}/u.test(rest);
    return found.map(([start, end]) => ({ above: before.slice(0, start), below: before.slice(end), isJapanese }));
  });
  // Next to Japanese, or a space away from it in a Japanese line. An English line can name 「田中さん」 too, so
  // that is one with other hiragana or without other Latin words.
  const inJapanese = ({ above, below, isJapanese }: (typeof places)[number]) => {
    const near = (text: string) => (isJapanese ? text.trim() : text);
    return JAPANESE_END.test(near(above)) || JAPANESE_START.test(near(below));
  };
  const japanese = EAST_ASIAN.test(typed) || places.some(inJapanese);
  const atStart = places.length > 0 && places.every((p) => startsSentence(p.above));
  const within = (text: string) =>
    japanese
      ? `これはいつも ${text.trim()} という名前でここにあります`
      : `${atStart ? "" : "it was about "}${text.trim()} for the rest of the day and the week`;
  return newTerms(within(words), within(typed), known);
}

/** The words that a correction by hand brought in and that Whisper could learn as terms. None if the
 *  text was rewritten rather than corrected. */
export function newTerms(before: string, after: string, known: string[]): string[] {
  const isNew: boolean[] = [];
  for (const piece of markNewWords(before, after)) {
    for (let i = 0; i < piece.text.length; i++) isNew.push(piece.isNew);
  }
  let at = 0;
  const words = wordsOf(after).map((word) => {
    const start = at;
    at += word.length;
    return { start, end: at, isNew: isNew[start] };
  });
  const spoken = words.filter((w) => HAS_WORD.test(after.slice(w.start, w.end)));
  if (spoken.filter((w) => w.isNew).length * 2 > spoken.length) return [];

  const found: Span[] = [];
  const add = (span: Span) => {
    const last = found[found.length - 1];
    // "Claude Code" is one term.
    if (last && after.slice(last.end, span.start) === " ") last.end = span.end;
    else found.push({ ...span });
  };
  // New Latin words side by side. In an English text only a name can be told from an everyday word.
  let latin: Span[] = [];
  const addLatin = () => {
    if (latin.length === 0) return;
    const isInJapanese = /^ ?\p{Script=Hiragana}/u.test(after.slice(latin[latin.length - 1].end));
    const names = latin.filter((w, i) => {
      if (isInJapanese) return true;
      const text = after.slice(w.start, w.end);
      const above = after.slice(0, w.start);
      // The first word of a sentence always has a capital letter. The next one tells whether it is a name.
      const next = latin[i + 1];
      const isInName = !!next && /\p{Lu}/u.test(after.slice(next.start, next.end));
      return /[\p{Lu}\p{N}]/u.test(startsSentence(above) && !isInName ? text.slice(1) : text);
    });
    names.forEach(add);
    latin = [];
  };
  for (const { 0: text, index } of after.matchAll(RUN)) {
    const run = { start: index, end: index + text.length };
    if (EAST_ASIAN.test(text)) {
      addLatin();
      const part = newPart(run, words, after);
      // 「3件」 and 「午後3時」 are no terms, but "GPT-4" may be one.
      const hasNumber = words.some(
        (w) => w.start >= run.start && w.end <= run.end && NUMBER.test(after.slice(w.start, w.end)) &&
          !/[\p{Script=Latin}][.-]?$/u.test(after.slice(run.start, w.start)),
      );
      if (part && !hasNumber) add(part);
      continue;
    }
    const word = text.replace(/['’]s$/, "");
    const isTerm =
      isNew.slice(run.start, run.end).includes(true) &&
      !/^\p{N}/u.test(word) && !CONTRACTION.test(word) && !EVERYDAY.test(word);
    const last = latin[latin.length - 1];
    if (last && (!isTerm || after.slice(last.end, run.start) !== " ")) addLatin();
    if (isTerm) latin.push({ start: run.start, end: run.start + word.length });
  }
  addLatin();
  const terms = [...new Set(found.map((f) => after.slice(f.start, f.end)))].filter(
    (term) => term.length > 1 && term.length <= LONGEST_TERM && !known.includes(term),
  );
  return terms.length > MOST_TERMS ? [] : terms;
}
