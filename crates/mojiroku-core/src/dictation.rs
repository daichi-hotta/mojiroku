//! Text for dictation into other apps (ADR-0065).
//!
//! The local model may only take out fillers, repeated words and the first half of a correction,
//! and add punctuation. `checked_text` puts back every other word that is missing instead of
//! trusting the model: a wrong text would go straight into someone's message.

use std::ops::Range;

use crate::lang::Lang;
use crate::Transcript;

/// Words that are always fillers. A Japanese one starts after a pause or one of [`BEFORE_FILLER_JA`],
/// because 「へえーと」 has another 「えーと」 in it.
const FILLERS_JA: &[&str] = &[
    "えーと",
    "えーっと",
    "えっと",
    "えっとー",
    "えーとー",
    "ええと",
    "ええっと",
    "えー",
    "うーん",
    "うーんと",
    "あのー",
    "そのー",
    "んー",
    "んーと",
];
/// How a word before a filler ends: 「今日はえっと」, but not 「教えっと」 or 「ねえー」.
const BEFORE_FILLER_JA: &str = "はがをにでとのもらどばたす";
const FILLERS_EN: &[&str] = &["um", "umm", "uh", "uhh", "uhm", "erm", "hmm", "ah"];
/// Words that are fillers only with a pause on both sides: 「で、」 but not 「3時で」, and
/// 「なんか、」 but not 「なんか食べる」. A yes such as 「うん」 or "okay" is an answer and no filler.
const PAUSED_FILLERS_JA: &[&str] = &[
    "あ",
    "え",
    "えと",
    "あのう",
    "あの",
    "その",
    "で",
    "こう",
    "ま",
    "まあ",
    "まー",
    "なんか",
];
const PAUSED_FILLERS_EN: &[&str] = &["er", "mm", "so", "well", "like", "you know"];
/// Words between a mistake and its correction.
const CORRECTIONS_JA: &[&str] = &[
    "いや",
    "違う",
    "違った",
    "違います",
    "じゃない",
    "じゃないや",
    "じゃなくて",
    "じゃなかった",
    "ではなく",
    "ではなくて",
    "間違えた",
    "間違えました",
    "もとい",
    "訂正",
];
const CORRECTIONS_EN: &[&str] = &[
    "no wait",
    "wait no",
    "no sorry",
    "scratch that",
    "or rather",
    "actually no",
    "actually make it",
    "no make it",
    "i mean",
];
/// These are common without any mistake: 「田中さん、すみません、鈴木さんが遅れます」. They count only
/// between two numbers or days.
const EVERYDAY_CORRECTIONS_JA: &[&str] =
    &["ごめん", "ごめんなさい", "すみません", "やっぱり", "やっぱ"];
const EVERYDAY_CORRECTIONS_EN: &[&str] = &["sorry", "actually", "wait"];
/// Words that nobody says twice in a row on purpose. "He had had enough" is no stutter.
const STUTTERS_EN: &[&str] = &[
    "a", "an", "the", "and", "i", "we", "he", "she", "they", "my", "your", "our",
];
/// How far to look back for a mistake, in tokens (a Japanese character or a word).
const LONGEST_MISTAKE: usize = 12;
/// The longest repeated phrase, in tokens.
const LONGEST_REPEAT: usize = 12;
const TITLES_JA: &[&str] = &["さん", "くん", "ちゃん", "さま"];
/// What may follow the wrong word. With は, が or も it is a statement of its own:
/// 「水曜は違う、木曜なら空いてる」.
const ENDINGS_JA: &[&str] = &[
    "", "の", "を", "と", "に", "で", "へ", "から", "まで", "より",
];
/// With one of these the new word is one more and no correction: 「火曜に、やっぱり水曜にも」.
const ALSO_JA: &[&str] = &["も", "にも", "でも", "へも", "とも", "からも", "までも"];
const ALSO_EN: &[&str] = &["too", "also", "either", "as well"];
/// Words that often have no particle after them: 「来週水曜」.
const TIME_WORDS_JA: &[&str] = &[
    "今日",
    "明日",
    "昨日",
    "明後日",
    "今週",
    "来週",
    "再来週",
    "先週",
    "今月",
    "来月",
    "先月",
    "今年",
    "来年",
    "毎日",
    "毎週",
    "毎月",
    "午前",
    "午後",
    "今朝",
    "今夜",
    "曜日",
];
const UNITS_JA: &str = "曜日月週年時分円人個回本枚階番歳案%";
/// These may follow a unit: 「10時半」.
const AFTER_UNIT_JA: &str = "半間前後頃台目";
const KANJI_NUMBERS: &str = "〇零一二三四五六七八九十百千万";
const DAYS_EN: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
const NUMBERS_EN: &[&str] = &[
    "zero",
    "oh",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "thousand",
    "million",
];

/// The transcript as one text, as Whisper wrote it.
pub fn spoken_text(transcript: &Transcript, lang: Lang) -> String {
    let mut text = String::new();
    for segment in &transcript.segments {
        let next = segment.text.trim();
        // "README" and "file" must not become one word in Japanese either.
        let two_words = text.ends_with(|c: char| c.is_ascii_alphanumeric())
            && next.starts_with(|c: char| c.is_ascii_alphanumeric());
        if !text.is_empty() && !next.is_empty() && (lang == Lang::En || two_words) {
            text.push(' ');
        }
        text.push_str(next);
    }
    text
}

/// The cleaned text with every word that was said, or `None` if it has a word that was not said
/// or another order. Only these may be missing from it:
/// - fillers;
/// - the first copy of a repeated word or phrase without a number;
/// - in "A, no wait, B", the A together with the "no wait", if both are the same kind of word, such
///   as two days. Never the B, and never the "no wait" alone, because "A, B" reads as a list.
///
/// Any other missing word is put back where it was said. A text that lacks more words than it has
/// is refused too.
pub fn checked_text(spoken: &str, cleaned: &str, lang: Lang) -> Option<String> {
    let cleaned = match_spacing(spoken, cleaned.trim());
    let said = tokens(spoken);
    let kept = tokens(&cleaned);
    if kept.is_empty() {
        return None;
    }
    let steps = align(&said, &kept, &cuts(&said, lang))?;

    let mut text = String::new();
    // The end of the last word taken from `cleaned`, and whether a word was put back after it.
    let (mut cleaned_end, mut put_back) = (0, false);
    // The last word of the spoken text that is in the result.
    let mut last = None;
    for step in steps {
        let (i, from_model) = match step {
            // After a word that was put back, the model may have started a sentence here.
            Step::Keep(i, j) if !put_back => (i, Some(&kept[j])),
            Step::Keep(i, _) | Step::PutBack(i) => (i, None),
        };
        let (gap, word) = match from_model {
            Some(word) => (
                &cleaned[cleaned_end..word.start],
                &cleaned[word.start..word.end],
            ),
            None => (
                gap_before(spoken, &said, i),
                &spoken[said[i].start..said[i].end],
            ),
        };
        let gap = checked_gap(gap, spoken, &said, last, i);
        if from_model.is_some() || !text.is_empty() {
            text.push_str(gap);
        } else {
            // The minus of a number, but not the pause after a filler.
            text.push_str(
                gap.trim_start_matches(|c: char| c.is_whitespace() || "、,。.".contains(c)),
            );
        }
        text.push_str(word);
        last = Some(i);
        put_back = matches!(step, Step::PutBack(_));
        if let Step::Keep(_, j) = step {
            cleaned_end = kept[j].end;
        }
    }
    text.push_str(&cleaned[cleaned_end..]);
    Some(text)
}

/// What the model wrote before said[i], unless that changes a number. `last` is the word before it
/// in the result.
fn checked_gap<'a>(
    gap: &'a str,
    spoken: &'a str,
    said: &[Token],
    last: Option<usize>,
    i: usize,
) -> &'a str {
    let spoken_gap = gap_before(spoken, said, i);
    if !said[i].is_number() && !said[i].is_sign() {
        return gap;
    }
    // 「千、二百円」 is not 「千二百円」, and 「十二時」 is not 「十、二時」.
    if let Some(last) = last.filter(|&last| said[last].is_number()) {
        if last + 1 == i {
            return spoken_gap;
        }
        return [gap_before(spoken, said, last + 1), spoken_gap]
            .into_iter()
            .find(|gap| !gap.trim().is_empty())
            .unwrap_or(" ");
    }
    // 「-5度」 and 「.5度」 are not 「5度」.
    let has_dash = |gap: &str| gap.contains(|c| "-—–−".contains(half(c)));
    let point = |gap: &str| gap.ends_with(['.', ',']);
    if has_dash(gap) != has_dash(spoken_gap) || point(gap) != point(spoken_gap) {
        return spoken_gap;
    }
    gap
}

/// A Japanese character, a word in another script, or a number.
struct Token {
    /// Without case and width.
    text: String,
    /// Where it is in the source, in bytes.
    start: usize,
    end: usize,
    /// Punctuation stands before it, or it is the first one.
    pause: bool,
    /// A sentence ended before it.
    new_sentence: bool,
    /// Only a hyphen stands before it: "so-so".
    joined: bool,
    capital: bool,
}

impl Token {
    fn starts_with(&self, matches: impl Fn(char) -> bool) -> bool {
        self.text.chars().next().is_some_and(matches)
    }

    fn is_japanese(&self) -> bool {
        self.starts_with(is_japanese)
    }

    fn is_hiragana(&self) -> bool {
        self.starts_with(|c| matches!(c, 'ぁ'..='ゖ'))
    }

    /// A sign such as % or ¥, which belongs to the word beside it.
    fn is_sign(&self) -> bool {
        !self.starts_with(char::is_alphanumeric)
    }

    fn is_number(&self) -> bool {
        self.starts_with(|c| c.is_numeric() || KANJI_NUMBERS.contains(c))
            || NUMBERS_EN.contains(&self.text.as_str())
    }

    fn is_kanji(&self) -> bool {
        self.starts_with(|c| matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'))
    }
}

fn tokens(source: &str) -> Vec<Token> {
    let chars: Vec<(usize, char)> = source.char_indices().map(|(i, c)| (i, half(c))).collect();
    let in_word = |c: char| c.is_alphanumeric() && !is_japanese(c);
    let mut out: Vec<Token> = Vec::new();
    let (mut pause, mut new_sentence) = (true, false);
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_whitespace() || PUNCTUATION.contains(c) {
            pause |= !c.is_whitespace();
            new_sentence |= "。.!?".contains(c);
            i += 1;
            continue;
        }
        let first = i;
        i += 1;
        // "3.5", "1,500", "main.ts", "10:30" and "don't" are one token, so none of them can turn
        // into another number or word.
        while in_word(c) && i < chars.len() {
            let joins = ".,:'\u{2019}".contains(chars[i].1)
                && chars.get(i + 1).is_some_and(|next| in_word(next.1));
            if !in_word(chars[i].1) && !joins {
                break;
            }
            i += 1;
        }
        let joined = out
            .last()
            .is_some_and(|before| &source[before.end..start] == "-");
        out.push(Token {
            text: chars[first..i]
                .iter()
                .map(|&(_, c)| if c == '\u{2019}' { '\'' } else { c })
                .flat_map(char::to_lowercase)
                .collect(),
            start,
            end: chars.get(i).map_or(source.len(), |next| next.0),
            pause,
            new_sentence,
            joined,
            capital: c.is_uppercase(),
        });
        (pause, new_sentence) = (false, false);
    }
    out
}

const PUNCTUATION: &str = "、。，．・…‥「」『』（）“”‘’—–,.!?:;\"'()-";

/// Full-width letters, digits and signs as their ASCII form.
fn half(c: char) -> char {
    match c {
        '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

/// The source between a token and the one before it.
fn gap_before<'a>(source: &'a str, tokens: &[Token], i: usize) -> &'a str {
    let start = if i == 0 { 0 } else { tokens[i - 1].end };
    &source[start..tokens[i].start]
}

/// Where the words of `list` that start at token `at` end. A Japanese word has no pause inside:
/// 「はい、やります」 has no 「いや」.
fn ends<'a>(
    said: &'a [Token],
    at: usize,
    list: &'a [&str],
    lang: Lang,
) -> impl Iterator<Item = usize> + 'a {
    list.iter().filter_map(move |word| {
        let mut end = at;
        let mut rest = *word;
        while !rest.is_empty() {
            let token = said.get(end)?;
            if lang == Lang::Ja && end > at && token.pause {
                return None;
            }
            rest = rest.strip_prefix(token.text.as_str())?;
            // English words end where the token ends.
            if lang == Lang::En && !rest.is_empty() {
                rest = rest.strip_prefix(' ')?;
            }
            end += 1;
        }
        Some(end)
    })
}

/// A piece of the spoken text that may be missing. It starts at the token it is listed under.
struct Cut {
    end: usize,
    /// A mistake with its correction word, and not a filler or a repeat.
    correction: bool,
}

/// The pieces that may be missing, for every token.
fn cuts(said: &[Token], lang: Lang) -> Vec<Vec<Cut>> {
    let (fillers, paused_fillers) = match lang {
        Lang::Ja => (FILLERS_JA, PAUSED_FILLERS_JA),
        Lang::En => (FILLERS_EN, PAUSED_FILLERS_EN),
    };
    let pause_at = |i: usize| said.get(i).is_none_or(|token| token.pause);
    let filler_cuts: Vec<Vec<usize>> = (0..said.len())
        .map(|i| {
            let mut out = Vec::new();
            let after_word = |i: usize| said[i - 1].starts_with(|c| BEFORE_FILLER_JA.contains(c));
            if lang == Lang::En || said[i].pause || after_word(i) {
                out.extend(ends(said, i, fillers, lang));
            }
            // The mm of "5-mm" is a unit.
            if said[i].pause && (i == 0 || !said[i - 1].is_number()) {
                out.extend(ends(said, i, paused_fillers, lang).filter(|&end| pause_at(end)));
            }
            // "uh-huh" is a yes, and "so-so" is one word.
            let joined = |i: usize| said.get(i).is_some_and(|token| token.joined);
            out.retain(|&end| !joined(i) && !joined(end));
            out
        })
        .collect();
    // Every place reached from `at` by leaving out fillers.
    let after_fillers = |at: usize| {
        let mut reached = vec![at];
        let mut next = 0;
        while next < reached.len() {
            for &end in filler_cuts.get(reached[next]).into_iter().flatten() {
                if !reached.contains(&end) {
                    reached.push(end);
                }
            }
            next += 1;
        }
        reached
    };

    let cut = |end: usize, correction: bool| Cut { end, correction };
    let mut cuts: Vec<Vec<Cut>> = filler_cuts
        .iter()
        .map(|ends| ends.iter().map(|&end| cut(end, false)).collect())
        .collect();
    for i in 0..said.len() {
        // "the uh the": the first copy and the fillers after it.
        for len in 1..=LONGEST_REPEAT.min((said.len() - i) / 2) {
            // "five five" may be two digits of one number, "Bora Bora" is a name, and "not not"
            // means something else than "not".
            let last = i + len - 1;
            if said[last].is_number() || said[last].text == "not" || is_name(said, last) {
                break;
            }
            // 「ひとつひとつ」 is one word.
            let clear = said[i + len].pause
                || (lang == Lang::En && len == 1 && STUTTERS_EN.contains(&said[i].text.as_str()));
            // 「京、京」 in 「東京、京都」 is no repeat.
            if !starts_word(said, i) || !ends_word(said, i + len) {
                continue;
            }
            for next in after_fillers(i + len) {
                if same_words(said, i, next, len)
                    && ends_word(said, next + len)
                    && (clear || next > i + len)
                    && !said[next].joined
                    && !said[i + 1..=next].iter().any(|token| token.new_sentence)
                    // "Will will send it"
                    && (0..len).all(|k| said[i + k].capital == said[next + k].capital)
                {
                    cuts[i].push(cut(next, false));
                }
            }
        }
        // "A, uh, no wait, B": i is where the "no wait" starts.
        for (correction_end, everyday) in corrections(said, i, lang) {
            for end in after_fillers(correction_end) {
                if end >= said.len() {
                    continue;
                }
                for mistake_end in i.saturating_sub(LONGEST_MISTAKE)..=i {
                    if mistake_end == 0 || !after_fillers(mistake_end).contains(&i) {
                        continue;
                    }
                    for start in
                        mistake_starts(said, mistake_end, end, everyday, lang, &after_fillers)
                    {
                        if !said[start + 1..=end].iter().any(|token| token.new_sentence) {
                            cuts[start].push(cut(end, true));
                        }
                    }
                }
            }
        }
    }
    cuts
}

fn same_words(said: &[Token], a: usize, b: usize, len: usize) -> bool {
    match (said.get(a..a + len), said.get(b..b + len)) {
        (Some(a), Some(b)) => same_text(a, b),
        _ => false,
    }
}

fn same_text(a: &[Token], b: &[Token]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.text == b.text)
}

/// Where the correction words that start at `at` end, and whether they are everyday words.
///
/// 「じゃない」 and 「違う」 can also describe the next word: 「本人じゃない人」. So a Japanese one needs a
/// pause on one side, unless its form cannot do that: 「3時じゃなくて4時」.
fn corrections(said: &[Token], at: usize, lang: Lang) -> Vec<(usize, bool)> {
    let (always, everyday) = match lang {
        Lang::Ja => (CORRECTIONS_JA, EVERYDAY_CORRECTIONS_JA),
        Lang::En => (CORRECTIONS_EN, EVERYDAY_CORRECTIONS_EN),
    };
    ends(said, at, always, lang)
        .map(|end| (end, false))
        .chain(ends(said, at, everyday, lang).map(|end| (end, true)))
        .filter(|&(end, _)| {
            lang == Lang::En
                || said[at].pause
                || said.get(end).is_none_or(|token| token.pause)
                || matches!(said[end - 1].text.as_str(), "て" | "く")
        })
        .collect()
}

/// Where the A of "A, no wait, B" can start, if it ends at `end` and the B starts at `correction`.
///
/// The B replaces one word of the A with another one of the same kind and says all others again. A
/// word that it does not say again is no part of the A: 「来週の水曜、いや木曜」 is still about 来週.
fn mistake_starts(
    said: &[Token],
    end: usize,
    correction: usize,
    everyday: bool,
    lang: Lang,
    after_fillers: &dyn Fn(usize) -> Vec<usize>,
) -> Vec<usize> {
    let mut starts = Vec::new();
    for start in end.saturating_sub(LONGEST_MISTAKE)..end {
        if !starts_word(said, start) {
            continue;
        }
        let again = (0..end - start - 1)
            .take_while(|&i| same_words(said, start + i, correction + i, 1))
            .count();
        let word = (start..=start + again)
            .rev()
            .find(|&i| starts_word(said, i))
            .unwrap_or(start);
        let word_end = next_word(said, word, end);
        let new_word = correction + word - start;
        // 「水曜の10時、いや木曜の10時」: the rest comes right after the new word.
        // "Monday is fine, actually Tuesday is fine": after an everyday word both can be meant.
        let rest_again = word_end == end
            || !everyday
                && after_fillers(next_word(said, new_word, said.len()))
                    .into_iter()
                    .any(|i| same_words(said, word_end, i, end - word_end));
        if !rest_again || !same_kind(said, word..word_end, new_word, everyday, lang) {
            continue;
        }
        starts.push(start);
        // 「5人で、5人じゃなくて6人で」
        let len = end - start;
        for particle in 0..=2 {
            if said[start].pause && start >= len + particle {
                let copy = start - len - particle;
                if starts_word(said, copy)
                    && same_words(said, copy, start, len)
                    && said[copy + len..start].iter().all(Token::is_hiragana)
                {
                    starts.push(copy);
                }
            }
        }
    }
    starts
}

/// Where the word that starts at `at` ends, at most `end`.
fn next_word(said: &[Token], at: usize, end: usize) -> usize {
    (at + 1..end).find(|&i| starts_word(said, i)).unwrap_or(end)
}

/// A capital letter where no sentence starts. Whisper writes "I'm" with one too.
fn is_name(said: &[Token], i: usize) -> bool {
    let token = &said[i];
    i > 0
        && token.capital
        && !token.new_sentence
        && !matches!(token.text.as_str(), "i" | "i'm" | "i'll" | "i've" | "i'd")
}

/// Whether the word at `b` can correct the word `a`: two numbers with one unit, two days, two names,
/// or two nouns with the same last kanji, such as 「東京駅」 and 「品川駅」. After an everyday word
/// only numbers and days count.
fn same_kind(said: &[Token], a: Range<usize>, b: usize, everyday: bool, lang: Lang) -> bool {
    if b >= said.len() || also(said, b, lang) {
        return false;
    }
    let b = b..next_word(said, b, said.len());
    match lang {
        Lang::En => same_kind_en(said, a, b, everyday),
        Lang::Ja => same_kind_ja(&said[a], &said[b], everyday),
    }
}

/// Whether the word at `b`, or one that belongs to it, comes on top of what was said before.
fn also(said: &[Token], b: usize, lang: Lang) -> bool {
    let until = |end: fn(&Token) -> bool| {
        (b + 1..said.len())
            .find(|&i| end(&said[i]))
            .unwrap_or(said.len())
    };
    match lang {
        Lang::En => (b..until(|token| token.new_sentence))
            .any(|i| ends(said, i, ALSO_EN, lang).next().is_some()),
        // 「水曜と木曜も」, but not the も of 「行くかもしれない」.
        Lang::Ja => {
            let end = until(|token| token.pause);
            (b..end).filter(|&i| starts_word(said, i)).any(|i| {
                let (stem, ending) = split_ending(&said[i..next_word(said, i, end)]);
                !stem.is_empty() && ALSO_JA.iter().any(|also| ending.starts_with(also))
            })
        }
    }
}

fn same_kind_en(said: &[Token], a: Range<usize>, b: Range<usize>, everyday: bool) -> bool {
    // The $ of "$5".
    let sign = usize::from(said[a.start].is_sign());
    let (first, second) = (a.start + sign, b.start + sign);
    if first >= a.end || second >= b.end || !same_words(said, a.start, b.start, sign) {
        return false;
    }
    let is_day = |i: usize| DAYS_EN.contains(&said[i].text.as_str());
    // The % of "5%".
    same_words(said, first + 1, second + 1, a.end - first - 1)
        && ((said[first].is_number() && said[second].is_number())
            || (is_day(first) && is_day(second))
            || (!everyday && is_name(said, first) && is_name(said, second)))
}

fn same_kind_ja(a: &[Token], b: &[Token], everyday: bool) -> bool {
    let (a, a_ending) = split_ending(a);
    let (b, b_ending) = split_ending(b);
    let after_title = |ending: &str| {
        TITLES_JA
            .iter()
            .find_map(|title| ending.strip_prefix(title).map(str::to_owned))
    };
    let (a_title, b_title) = (after_title(&a_ending), after_title(&b_ending));
    let a_rest = a_title.as_ref().unwrap_or(&a_ending);
    let (Some(a_last), Some(b_last)) = (a.last(), b.last()) else {
        return false;
    };
    if !ENDINGS_JA.contains(&a_rest.as_str()) {
        return false;
    }
    // More characters than the new word has may be two words: 「鈴木部長、いや課長」.
    let short = a.len() <= b.len().max(2);
    if a_title.is_some() || b_title.is_some() {
        return a_title.is_some() && b_title.is_some() && short && !everyday;
    }
    let digits = |word: &[Token]| word.iter().take_while(|token| token.is_number()).count();
    let (a_digits, b_digits) = (digits(a), digits(b));
    if a_digits > 0 || b_digits > 0 {
        return a_digits > 0 && b_digits > 0 && same_unit(&a[a_digits..], &b[b_digits..]);
    }
    if a.len() == 1 && b.len() == 1 && !a_last.is_japanese() && !b_last.is_japanese() {
        return !everyday; // "index.ts" and "main.ts"
    }
    let same_last = a_last.is_kanji() && a_last.text == b_last.text;
    short && same_last && (!everyday || UNITS_JA.contains(&a_last.text))
}

/// Whether two numbers count the same: 「10時」 and 「11時半」. In 「14、いや15ピクセル」 the first unit
/// was not said yet.
fn same_unit(a: &[Token], b: &[Token]) -> bool {
    let same = a.len() == b.len() && same_text(a, b);
    let Some((unit, rest)) = a.split_first() else {
        return true;
    };
    same || (UNITS_JA.contains(&unit.text)
        && b.first().is_some_and(|other| other.text == unit.text)
        && rest.len() <= 1
        && rest.iter().all(|token| AFTER_UNIT_JA.contains(&token.text)))
}

/// A Japanese word without the hiragana at its end, and that hiragana. 「水曜日」 counts as 「水曜」.
fn split_ending(word: &[Token]) -> (&[Token], String) {
    let hiragana = word.iter().rev().take_while(|token| token.is_hiragana());
    let (mut stem, ending) = word.split_at(word.len() - hiragana.count());
    if let [day @ .., last] = stem {
        if last.text == "日" && day.last().is_some_and(|token| token.text == "曜") {
            stem = day;
        }
    }
    (
        stem,
        ending.iter().map(|token| token.text.as_str()).collect(),
    )
}

fn is_date_unit(token: &Token) -> bool {
    token.starts_with(|c| "月日曜年時".contains(c))
}

/// Whether a word such as 来週 ends before this token.
fn after_time_word(said: &[Token], i: usize) -> bool {
    TIME_WORDS_JA.iter().any(|word| {
        i.checked_sub(word.chars().count()).is_some_and(|at| {
            ends(said, at, std::slice::from_ref(word), Lang::Ja).any(|end| end == i)
        })
    })
}

/// Whether a word starts at this token. In Japanese only some places show it: cutting
/// 「中さん、いや」 out of 「田中さん、いや中さん」 would leave the wrong name.
fn starts_word(said: &[Token], i: usize) -> bool {
    if i == 0 || said[i].pause {
        return true;
    }
    let (before, token) = (&said[i - 1], &said[i]);
    if before.is_sign() || token.is_sign() {
        return !before.is_sign() && token.starts_with(|c| "¥￥$€£#@".contains(c));
    }
    if !token.is_japanese() {
        return true;
    }
    // 「3時」 and 「A案」 are one word.
    if !before.is_japanese() || token.is_hiragana() {
        return false;
    }
    before.is_hiragana()
        // 「三月十日」, but not 「数十人」.
        || (token.is_number() && is_date_unit(before))
        || ends(said, i, &["午前", "午後"], Lang::Ja).next().is_some()
        || (!token.starts_with(|c| "中末頃".contains(c)) && after_time_word(said, i))
}

/// Whether a word can end before this token.
fn ends_word(said: &[Token], i: usize) -> bool {
    said.get(i)
        .is_none_or(|token| token.is_hiragana() || starts_word(said, i))
}

enum Step {
    /// A word of the spoken text and the same word in the cleaned text.
    Keep(usize, usize),
    /// A word of the spoken text that the cleaned text should have.
    PutBack(usize),
}

/// Finds every word of `kept` in `said`, in order, so that the fewest words have to be put back.
/// `None` if `kept` has a word that is not there, or lacks more words than it has.
///
/// A correction is only taken out between two words that the model kept. Next to a word that has
/// to be put back, the model did not mean this correction but dropped more than it may.
fn align(said: &[Token], kept: &[Token], cuts: &[Vec<Cut>]) -> Option<Vec<Step>> {
    const NO_WAY: u16 = u16::MAX;
    let same =
        |i: usize, j: usize| i < said.len() && j < kept.len() && said[i].text == kept[j].text;
    // The number of words to put back from said[i] and kept[j] to the end. The last index is 1
    // if the word before was put back.
    let width = kept.len() + 1;
    let at = |i: usize, j: usize, after_put_back: usize| (i * width + j) * 2 + after_put_back;
    let mut cost = vec![NO_WAY; (said.len() + 1) * width * 2];
    cost[at(said.len(), kept.len(), 0)] = 0;
    cost[at(said.len(), kept.len(), 1)] = 0;
    let after_cut = |cost: &[u16], cut: &Cut, j: usize, after_put_back: usize| {
        if !cut.correction {
            cost[at(cut.end, j, after_put_back)]
        } else if after_put_back == 0 && same(cut.end, j) {
            cost[at(cut.end + 1, j + 1, 0)]
        } else {
            NO_WAY
        }
    };
    for i in (0..said.len()).rev() {
        for j in 0..width {
            for after_put_back in 0..2 {
                let mut best = cost[at(i + 1, j, 1)].saturating_add(1);
                if same(i, j) {
                    best = best.min(cost[at(i + 1, j + 1, 0)]);
                }
                for cut in &cuts[i] {
                    best = best.min(after_cut(&cost, cut, j, after_put_back));
                }
                cost[at(i, j, after_put_back)] = best;
            }
        }
    }
    if usize::from(cost[0]) > kept.len() {
        return None;
    }

    let mut steps = Vec::with_capacity(said.len());
    let (mut i, mut j, mut after_put_back) = (0, 0, 0);
    while i < said.len() {
        let best = cost[at(i, j, after_put_back)];
        if same(i, j) && cost[at(i + 1, j + 1, 0)] == best {
            steps.push(Step::Keep(i, j));
            (i, j, after_put_back) = (i + 1, j + 1, 0);
        } else if let Some(cut) = cuts[i]
            .iter()
            .find(|cut| after_cut(&cost, cut, j, after_put_back) == best)
        {
            i = cut.end;
            if cut.correction {
                steps.push(Step::Keep(i, j));
                (i, j) = (i + 1, j + 1);
            }
        } else {
            steps.push(Step::PutBack(i));
            (i, after_put_back) = (i + 1, 1);
        }
    }
    Some(steps)
}

/// Qwen likes to write "Node 20 以上" for "Node 20以上". Take out the spaces it puts between
/// Japanese and Latin characters unless the spoken text has some too.
fn match_spacing(spoken: &str, cleaned: &str) -> String {
    let mixed_space = |chars: &[char], i: usize| {
        chars[i] == ' '
            && i > 0
            && chars.get(i + 1).is_some_and(|next| {
                let previous = chars[i - 1];
                (is_japanese(previous) && next.is_ascii_graphic())
                    || (previous.is_ascii_graphic() && is_japanese(*next))
            })
    };
    let source: Vec<char> = spoken.chars().collect();
    if (0..source.len()).any(|i| mixed_space(&source, i)) {
        return cleaned.to_owned();
    }
    let chars: Vec<char> = cleaned.chars().collect();
    (0..chars.len())
        .filter(|&i| !mixed_space(&chars, i))
        .map(|i| chars[i])
        .collect()
}

fn is_japanese(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '！'..='～')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Segment;

    fn ja(spoken: &str, cleaned: &str) -> Option<String> {
        checked_text(spoken, cleaned, Lang::Ja)
    }

    fn en(spoken: &str, cleaned: &str) -> Option<String> {
        checked_text(spoken, cleaned, Lang::En)
    }

    #[track_caller]
    fn typed(result: Option<String>, expected: &str) {
        assert_eq!(result.as_deref(), Some(expected));
    }

    #[test]
    fn spoken_text_joins_segments_without_changing_them() {
        let segment = |text: &str| Segment {
            idx: 0,
            start_ms: 0,
            end_ms: 0,
            text: text.into(),
            speaker_id: None,
        };
        let transcript = Transcript {
            language: None,
            segments: vec![segment(" one two "), segment(""), segment("three")],
        };
        assert_eq!(spoken_text(&transcript, Lang::En), "one two three");
        assert_eq!(spoken_text(&transcript, Lang::Ja), "one two three");
        assert_eq!(spoken_text(&Transcript::default(), Lang::Ja), "");
    }

    // Many of the outputs below are what Qwen3.5 4B and 9B wrote while the instructions were tuned.

    #[test]
    fn fillers_repeats_and_settled_corrections_stay_out() {
        for (spoken, cleaned) in [
            (
                "えーと明日の打ち合わせなんですけど、3時から、あ、違う、4時からに変更してもらえますか",
                "明日の打ち合わせなんですけど、4時からに変更してもらえますか。",
            ),
            ("山田さんに、じゃない、山本さんに確認しておきます", "山本さんに確認しておきます。"),
            ("来週の水曜、いや木曜の午前中に予約お願いします", "来週の木曜の午前中に予約お願いします。"),
            ("火曜、あ、ごめん水曜の10時からで", "水曜の10時からで。"),
            ("明日は10時、いや10時半に来てください", "明日は10時半に来てください。"),
            (
                "午前中に、えー、5人で、5人じゃなくて6人で予約お願いします",
                "午前中に、6人で予約お願いします。",
            ),
            ("A案、いやB案でいきましょう", "B案でいきましょう。"),
            ("東京駅、違う、えーと、品川駅で待ち合わせ", "品川駅で待ち合わせ。"),
            ("その、その機能は、機能はまだ使えません", "その機能はまだ使えません。"),
            ("寄りすぎてる気がしていて、で、えーと、余白も違う", "寄りすぎてる気がしていて、余白も違う。"),
            ("えーと、えーと、はい", "はい。"),
            ("来週水曜、いや木曜に", "来週木曜に。"),
            ("来週の水曜、いや来週の木曜に", "来週の木曜に。"),
            ("水曜の10時、いや木曜の10時に", "木曜の10時に。"),
            ("3時の会議、いや4時の会議に出る", "4時の会議に出る。"),
            ("3月10日、いや11日です", "3月11日です。"),
            ("席は8人、8人じゃなくて9人で", "席は9人で。"),
            ("水曜日、いや木曜に", "木曜に。"),
            ("二十日、いや二十一日に", "二十一日に。"),
            ("マイケルさんに、いやジョンソンさんに", "ジョンソンさんに。"),
            ("田中さんと鈴木さん、いや佐藤さんを呼んで", "田中さんと佐藤さんを呼んで。"),
            ("3時、やっぱり4時で", "4時で。"),
            ("割引は50%、いや60%です", "割引は60%です。"),
            ("3時じゃなくて4時にして", "4時にして。"),
            ("4時、違う、5時に行くかもしれない", "5時に行くかもしれない。"),
            ("水曜の10時、いや、えー、木曜の、えーと、10時に", "木曜の10時に。"),
            ("なんか、まあ、いいと思う", "いいと思う。"),
        ] {
            typed(ja(spoken, cleaned), cleaned);
        }
        for (spoken, cleaned) in [
            (
                "um so I think we should uh ship it on Tuesday no wait Wednesday",
                "So I think we should ship it on Wednesday.",
            ),
            (
                "let's meet at the station at six uh actually make it six thirty",
                "Let's meet at the station at six thirty.",
            ),
            (
                "so it, you know, handles the uh the empty lines",
                "So it handles the empty lines.",
            ),
            ("refactor the the parser", "Refactor the parser."),
            (
                "tell John I mean Jane that it's ready",
                "Tell Jane that it's ready.",
            ),
            ("on Monday sorry on Thursday at ten", "On Thursday at ten."),
            ("it costs $5 no wait $6 a month", "It costs $6 a month."),
        ] {
            typed(en(spoken, cleaned), cleaned);
        }
    }

    #[test]
    fn what_the_model_left_as_spoken_stays() {
        for (spoken, cleaned) in [
            (
                "東京駅、違う、品川駅で待ち合わせ",
                "東京駅、違う、品川駅で待ち合わせ。",
            ),
            ("いや、それは違うと思う", "いや、それは違うと思う。"),
            (
                "嫌いじゃなくて、むしろ好きなんだよね",
                "嫌いじゃなくて、むしろ好きなんだよね。",
            ),
        ] {
            typed(ja(spoken, cleaned), cleaned);
        }
    }

    /// Each of these texts would have named the wrong person, day or time.
    #[test]
    fn a_correction_settled_the_wrong_way_is_typed_as_spoken() {
        for (spoken, cleaned, expected) in [
            // 9B, first instructions.
            (
                "来週の水曜、いや木曜の午前中に予約お願いします",
                "来週の水曜の午前中に予約お願いします。",
                "来週の水曜、いや木曜の午前中に予約お願いします。",
            ),
            // 4B: it would go to both people.
            (
                "田中さん、いや中田さんに送っといて",
                "田中さん、中田さんに送っといて。",
                "田中さん、いや中田さんに送っといて。",
            ),
            // The characters of the wrong name are all in the right one.
            (
                "田中さん、いや中田さんに送っといて",
                "田中さんに送っといて。",
                "田中さん、いや中田さんに送っといて。",
            ),
            (
                "田中さん、いや中さんに送っといて",
                "田中さんに送っといて。",
                "田中さん、いや中さんに送っといて。",
            ),
            (
                "13時、いや3時に集合",
                "13時に集合。",
                "13時、いや3時に集合。",
            ),
            ("15日、いや5日です", "15日です。", "15日、いや5日です。"),
            (
                "十三時、いや三時です",
                "十三時です。",
                "十三時、いや三時です。",
            ),
            (
                "火曜、あ、ごめん水曜の10時",
                "火曜の10時。",
                "火曜、ごめん水曜の10時。",
            ),
            (
                "田中さん、えー、いや中田さんに",
                "田中さん、中田さんに",
                "田中さん、いや中田さんに",
            ),
        ] {
            typed(ja(spoken, cleaned), expected);
        }
        typed(
            en(
                "ship it on Tuesday no wait Wednesday",
                "Ship it on Tuesday.",
            ),
            "Ship it on Tuesday no wait Wednesday.",
        );
        typed(
            en("on Monday sorry on Thursday at ten", "On Monday at ten."),
            "On Monday sorry on Thursday at ten.",
        );
        typed(
            en(
                "tell John I mean Jane that it's ready",
                "Tell John, Jane that it's ready.",
            ),
            "Tell John I mean Jane that it's ready.",
        );
    }

    /// Only the word before a correction can be wrong, not what was said before that word.
    #[test]
    fn nothing_but_the_mistake_gets_lost() {
        let refused_or_as_spoken = |spoken: &str, result: Option<String>| {
            let words = |text: &str| -> Vec<String> {
                tokens(text).into_iter().map(|token| token.text).collect()
            };
            if let Some(text) = result {
                assert_eq!(words(&text), words(spoken));
            }
        };
        for (spoken, cleaned) in [
            ("来週の水曜、いや木曜の午前中に予約", "木曜の午前中に予約。"),
            ("来週水曜、いや木曜の午前中に予約", "木曜の午前中に予約。"),
            ("水曜午前、いや午後に予約", "午後に予約。"),
            (
                "田中さんと鈴木さん、いや佐藤さんを呼んで",
                "佐藤さんを呼んで。",
            ),
            ("3月10日、いや11日です", "11日です。"),
            ("三月十日、いや十一日です", "十一日です。"),
            ("3月水曜、いや木曜です", "木曜です。"),
            ("値段は¥500、いや¥600です", "¥600です。"),
            ("それはりんご、いやみかんです", "みかんです。"),
            ("来週のりんご、いやみかんを送る", "みかんを送る。"),
            ("来週りんご、いやみかんを送る", "みかんを送る。"),
            ("来週いえ、いや公園で会おう", "公園で会おう。"),
            ("私うどん、いやラーメンにします", "ラーメンにします。"),
            (
                "3時にきてもらって、いや4時にしてください",
                "4時にしてください。",
            ),
            ("さっき送った資料、いや写真を見て", "写真を見て。"),
            ("再来週、いや来週に", "再来週に。"),
            ("はいやります、今日中に", "ります、今日中に。"),
            ("学生じゃない人も来ました", "人も来ました。"),
            ("最高じゃない、行こうよ", "行こうよ。"),
            ("駅前、違う店に行こう", "店に行こう。"),
            ("田中さん、すみません遅れます", "遅れます。"),
            (
                "田中さん、すみません鈴木さんが遅れます",
                "鈴木さんが遅れます。",
            ),
            ("カレー、やっぱり食べたい", "食べたい。"),
            ("メールではなく電話でお願いします", "電話でお願いします。"),
            ("東京だけではなく大阪でも売っている", "大阪でも売っている。"),
            (
                "東京だけ、じゃなくて大阪でも売っている",
                "大阪でも売っている。",
            ),
            ("なんか食べる", "食べる。"),
            ("まあまあです", "まあです。"),
            ("うん、行きます", "行きます。"),
            (
                "大阪支店の鈴木部長、いや課長に送って",
                "大阪支店の課長に送って。",
            ),
            ("東京本社、いや支社に送って", "支社に送って。"),
            ("田中さん、いや、それは無理です", "それは無理です。"),
            ("東京、京都に行く", "東京都に行く。"),
            ("田中、中村さんに送って", "田中村さんに送って。"),
            ("東、東京に行く", "東京に行く。"),
            ("明日は休み。休みの日に行く", "明日は休みの日に行く。"),
            ("明日じゃない？明後日は休み", "明後日は休み。"),
            ("火曜、やっぱり水曜も空いてる", "水曜も空いてる。"),
            ("水曜は違う、木曜なら空いてる", "木曜なら空いてる。"),
            ("3時会議室、いや4時に", "4時に。"),
            ("3時だけじゃなくて4時も空いてる", "4時も空いてる。"),
            ("今日食べ物、いや飲み物を買う", "飲み物を買う。"),
            ("火曜に、やっぱり水曜にも行く", "水曜にも行く。"),
            ("火曜、いや水曜と木曜も空いてる", "水曜と木曜も空いてる。"),
            ("水曜は空いてる、やっぱり木曜は空いてる", "木曜は空いてる。"),
            ("本人じゃない人がログインした", "人がログインした。"),
            ("今日じゃない日に行こう", "日に行こう。"),
            ("本社じゃない会社に送って", "会社に送って。"),
            ("MacじゃないPCで開いて", "PCで開いて。"),
            ("場所が違う場所に行った", "場所に行った。"),
            ("やり方を教えといて", "やり方を教いて。"),
            ("田中さんに伝えときます", "田中さんに伝きます。"),
            ("へえーと思った", "へ思った。"),
            ("あのうちに行く", "ちに行く。"),
            ("すみませんー、遅れます", "すみませ、遅れます。"),
            ("ひとつひとつ確認します", "ひとつ確認します。"),
            ("ひとりひとりに配る", "ひとりに配る。"),
        ] {
            refused_or_as_spoken(spoken, ja(spoken, cleaned));
        }
        for (spoken, cleaned) in [
            ("ship it on Tuesday no wait Wednesday", "Wednesday."),
            (
                "pay Tom twenty dollars no wait Sam because Tom owes twenty dollars",
                "Pay Sam because Tom owes twenty dollars.",
            ),
            ("cut it to 5 mm", "Cut it to 5."),
            ("cut it to 5-mm", "Cut it to 5."),
            ("take him to the ER", "Take him to the."),
            ("room five-oh-two", "Room five-two."),
            ("okay, I'll go", "I'll go."),
            ("Okay, sorry, Tuesday is fine", "Tuesday is fine."),
            (
                "Tom, no wait, the meeting is Friday",
                "The meeting is Friday.",
            ),
            (
                "take the red car no wait the blue car",
                "Take the blue car.",
            ),
            ("it's not not working", "It's not working."),
            ("We can stop. Stop by any time", "We can stop by any time."),
            ("it was so-so", "It was so."),
            ("uh-huh, that works", "Huh, that works."),
            ("Will will send it", "Will send it."),
            ("we flew to Bora Bora", "We flew to Bora."),
            ("He had had enough", "He had enough."),
            ("I know that that is wrong", "I know that is wrong."),
            ("whatever it is it is fine", "Whatever it is fine."),
            (
                "Monday is fine, actually Tuesday is fine too",
                "Tuesday is fine too.",
            ),
            (
                "Monday, no wait, Tuesday works as well",
                "Tuesday works as well.",
            ),
            (
                "Monday is fine, actually Tuesday is fine",
                "Tuesday is fine.",
            ),
            ("I met John on Friday no wait I have to go", "I have to go."),
            ("hi John sorry I'm late today", "Hi I'm late today."),
            (
                "I'm late sorry I'm stuck in traffic",
                "I'm stuck in traffic.",
            ),
            (
                "the meeting is long actually it's fine",
                "The meeting is it's fine.",
            ),
        ] {
            refused_or_as_spoken(spoken, en(spoken, cleaned));
        }
    }

    #[test]
    fn missing_words_are_put_back() {
        for (spoken, cleaned, expected) in [
            (
                "それは必要ないです",
                "それは必要です。",
                "それは必要ないです。",
            ),
            // 4B left out the また.
            (
                "直してみて、またスクリーンショットを送ります",
                "直してみて、スクリーンショットを送ります。",
                "直してみて、またスクリーンショットを送ります。",
            ),
            (
                "いろいろありました",
                "いろありました。",
                "いろいろありました。",
            ),
            (
                "3時からです。いや、それは違うと思います",
                "それは違うと思います。",
                "3時からです。いや、それは違うと思います。",
            ),
            ("はい、やります", "ります。", "はい、やります。"),
            ("割引は50%です", "割引は50です。", "割引は50%です。"),
        ] {
            typed(ja(spoken, cleaned), expected);
        }
        typed(en("do not ship it", "Do ship it."), "Do not ship it.");
        typed(en("it actually works", "It works."), "It actually works.");
        typed(
            en("We'll, uh, see you tomorrow", "See you tomorrow."),
            "We'll, see you tomorrow.",
        );
    }

    #[test]
    fn words_that_were_not_said_are_refused() {
        assert_eq!(ja("日本の首都はどこですか", "東京です。"), None);
        assert_eq!(en("what's the capital of France", "Paris."), None);
        assert_eq!(ja("明日行きます", "明日は行きます。"), None);
        assert_eq!(ja("Aを見てからBを見る", "Bを見てからAを見る。"), None);
        assert_eq!(
            en(
                "tell John I mean Jane that the build is broken",
                "Tell John that Jane said the build is broken."
            ),
            None
        );
    }

    #[test]
    fn a_text_that_lacks_most_words_is_refused() {
        let spoken =
            "今日は新しい画面のデザインを見直していました。明日までに直して、もう一度送ります";
        assert_eq!(ja(spoken, "もう一度送ります。"), None);
        assert_eq!(
            en(
                "can you send the report to the whole team I mean the leads",
                "The leads."
            ),
            None
        );
        assert_eq!(ja("えーと", "。"), None);
    }

    #[test]
    fn a_part_of_a_number_or_word_is_not_that_number_or_word() {
        assert_eq!(ja("15時に行く", "5時に行く。"), None);
        assert_eq!(ja("1500円です", "500円です。"), None);
        assert_eq!(ja("1、2回やる", "12回やる。"), None);
        assert_eq!(en("it costs 3.5 dollars", "It costs 35 dollars."), None);
        assert_eq!(en("I don't think so", "I do think so."), None);
        // Two fives may be two digits of one number.
        typed(
            ja("番号は5、5、2です", "番号は5、2です。"),
            "番号は5、5、2です。",
        );
        typed(
            ja("番号は五、五、二です", "番号は五、二です。"),
            "番号は五、五、二です。",
        );
        typed(
            ja("100円、100円、200円", "100円、200円"),
            "100円、100円、200円",
        );
        typed(
            en("my number is five five two", "My number is five two."),
            "My number is five five two.",
        );
    }

    #[test]
    fn a_sign_before_a_number_is_not_added() {
        typed(
            en("it was 5 degrees", "It was - 5 degrees."),
            "It was 5 degrees.",
        );
        typed(en("it costs $5", "It costs -$5."), "It costs $5.");
        typed(ja("千、二百円です", "千二百円です。"), "千、二百円です。");
        typed(ja("五、えーと、六です", "五六です。"), "五、六です。");
        typed(
            ja("大丈夫です3時に行きます", "大丈夫です。3時に行きます。"),
            "大丈夫です。3時に行きます。",
        );
        typed(ja("気温は5度です", "気温は-5度です。"), "気温は5度です。");
        typed(ja("気温は-5度です", "気温は-5度です。"), "気温は-5度です。");
        typed(ja("気温は-5度です", "気温は5度です。"), "気温は-5度です。");
        typed(
            ja("えーと、-5度の部屋です", "部屋です。"),
            "-5度の部屋です。",
        );
        typed(ja("十二時に行く", "十、二時に行く。"), "十二時に行く。");
        typed(
            en("twenty five people", "Twenty. five people."),
            "Twenty five people.",
        );
        typed(ja("3、5回です", "3-5回です。"), "3、5回です。");
        typed(
            en("it is 5 percent", "It is .5 percent."),
            "It is 5 percent.",
        );
        typed(
            en("a well known fact", "A well-known fact."),
            "A well-known fact.",
        );
    }

    #[test]
    fn a_word_after_one_that_was_put_back_starts_no_sentence() {
        typed(
            en("I think we should ship it", "We should ship it."),
            "I think we should ship it.",
        );
    }

    #[test]
    fn spaces_added_next_to_latin_words_are_removed() {
        typed(
            ja(
                "READMEのところにNode 20以上が必要って書いて",
                "README のところに Node 20 以上が必要って書いて。",
            ),
            "READMEのところにNode 20以上が必要って書いて。",
        );
        typed(
            ja("Node 20 以上が必要", "Node 20 以上が必要。"),
            "Node 20 以上が必要。",
        );
    }

    #[test]
    fn width_case_and_apostrophes_do_not_count_as_changes() {
        typed(
            ja("ｖ０．１を出します", "V0.1を出します。"),
            "V0.1を出します。",
        );
        typed(en("it’s fine", "It's fine."), "It's fine.");
        assert_eq!(en("we were late", "We we're late."), None);
    }

    /// Five minutes of speech must not keep the user waiting.
    #[test]
    fn a_long_text_is_checked() {
        let spoken = "えーと今日は新しい画面のデザインを見直していました、".repeat(80);
        let cleaned = "今日は新しい画面のデザインを見直していました。".repeat(80);
        typed(ja(&spoken, &cleaned), &cleaned);
    }
}
