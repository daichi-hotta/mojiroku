//! Text for dictation into other apps (ADR-0065).
//!
//! Whisper writes the punctuation. `tidy_text` takes out fillers, stutters and settled corrections
//! by rule, because the user waits for the text. It goes straight into someone's message, so
//! whatever can also be meant stays as it was spoken.

mod history;
mod paragraphs;

use std::ops::Range;

use crate::lang::Lang;
use crate::Transcript;
pub use history::{remove_old_audio, Dictation, DictationHistory};
pub use paragraphs::{dictated_text, LineBreaks};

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
/// The words above that go. The others only do not count between a mistake and its correction, because
/// they can mean something: 「あ、そうだ」, 「こう、手を上げて」.
const EMPTY_WORDS_JA: &[&str] = &["あの", "ま", "まあ", "まー", "なんか"];
const EMPTY_WORDS_EN: &[&str] = &["er", "mm", "like", "you know"];
/// Words between a mistake and its correction.
const CORRECTIONS_JA: &[&str] = &[
    "いや",
    "違います",
    "じゃないや",
    "じゃなくて",
    "ではなく",
    "ではなくて",
    "間違えました",
    "もとい",
    "訂正",
];
/// These can also describe the word after them: 「違う店」. They count only with a pause after them.
const PAUSED_CORRECTIONS_JA: &[&str] = &["違う", "違った", "じゃない", "じゃなかった", "間違えた"];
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
/// between two numbers or two days of the week.
const EVERYDAY_CORRECTIONS_JA: &[&str] =
    &["ごめん", "ごめんなさい", "すみません", "やっぱり", "やっぱ"];
const EVERYDAY_CORRECTIONS_EN: &[&str] = &["sorry", "actually", "wait"];
/// Words that nobody says twice in a row on purpose. "He had had enough" is no stutter.
const STUTTERS_EN: &[&str] = &["a", "an", "the", "and", "my", "your", "our"];
/// The same, but after a comma only at the start of a clause: "between you and I, I think".
const CLAUSE_STUTTERS_EN: &[&str] = &["i", "we", "he", "she", "they"];
/// The sentence goes on after these, as after the words that nobody says twice.
const GOES_ON_EN: &[&str] = &[
    "am", "are", "at", "because", "but", "can", "could", "for", "from", "if", "is", "of", "or",
    "should", "til", "to", "until", "was", "were", "will", "with", "would",
];
/// A comma stands after these when they start a sentence, also without a filler: "Yes, that works".
const COMMA_AFTER_EN: &[&str] = &[
    "actually",
    "ah",
    "alright",
    "anyway",
    "besides",
    "hello",
    "hey",
    "hi",
    "however",
    "no",
    "oh",
    "ok",
    "okay",
    "sorry",
    "unfortunately",
    "well",
    "wow",
    "yeah",
    "yes",
];
/// The longest thing in a list, in words: "orange juice".
const LONGEST_ITEM: usize = 3;
/// And before these: "I like it, but it is late".
const COMMA_BEFORE_EN: &[&str] = &["but", "ma'am", "madam", "sir"];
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
/// What may follow the new word in English. Everything else may start a statement of its own:
/// "at 3, actually 2 people can't come".
const AFTER_NUMBER_EN: &[&str] = &["a", "an", "instead", "please"];
const AFTER_WORD_EN: &[&str] = &["at", "on", "that", "instead", "please"];
const CLOCK_EN: &[&str] = &["am", "pm", "a.m", "p.m", "o'clock"];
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
    "billion",
];

/// The transcript as one text, as Whisper wrote it.
pub fn spoken_text(transcript: &Transcript, lang: Lang) -> String {
    let mut text = String::new();
    for segment in &transcript.segments {
        let next = segment.text.trim();
        // "README" and "file" must not become one word in Japanese either, nor "Thank you." and "See you."
        // stand without a space.
        let two_words = text.ends_with(|c: char| c.is_ascii_alphanumeric())
            && next.starts_with(|c: char| c.is_ascii_alphanumeric())
            || text.ends_with(['.', '!', '?', ','])
                && next.starts_with(|c: char| c.is_ascii_alphabetic());
        if !text.is_empty() && !next.is_empty() && (lang == Lang::En || two_words) {
            text.push(' ');
        }
        text.push_str(next);
    }
    text
}

/// The spoken text without what the user did not mean to write:
/// - fillers;
/// - the first copy of a word that was started twice: 「そ、それは」, "the the";
/// - in "A, no wait, B", the A together with the "no wait", if both are the same kind of word, such
///   as two days.
pub fn tidy_text(spoken: &str, lang: Lang) -> String {
    let text = without_slips(spoken, lang);
    if text.is_empty() {
        // Somebody who says nothing but "um" may want just that.
        return spoken.trim().to_owned();
    }
    text
}

/// [`tidy_text`], but empty for fillers alone.
fn without_slips(spoken: &str, lang: Lang) -> String {
    let said = tokens(spoken);
    let cuts = cuts(spoken, &said, lang);
    let mut text = String::new();
    // Where the last pieces that were taken out start, and whether all of them were fillers.
    let mut gone: Option<(usize, bool)> = None;
    let mut i = 0;
    while i < said.len() {
        if let Some(cut) = &cuts[i] {
            let (start, fillers) = gone.unwrap_or((i, true));
            gone = Some((start, fillers && cut.filler));
            i = cut.end;
            continue;
        }
        let gap = gap_before(spoken, &said, i);
        let word = &spoken[said[i].start..said[i].end];
        match gone.take() {
            None => {
                text.push_str(gap);
                text.push_str(word);
            }
            Some((start, fillers)) => {
                let before = gap_before(spoken, &said, start);
                // The dot of ".NET" belongs to the word. Without a space or a comma before it, it is the full
                // stop of the filler unless the word is known for its dot.
                let has_dot = ["NET", "env", "gitignore"].iter().any(|name| {
                    let rest = word.strip_prefix(name);
                    rest.is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
                });
                let is_alone = lang == Lang::Ja && !before.ends_with('.');
                let (gap, dot) = match gap.strip_suffix('.') {
                    // The gap of "..." ends with a dot.
                    Some(gap)
                        if gap.ends_with(|c: char| c.is_whitespace() || "、。，,".contains(c))
                            || has_dot && (gap.ends_with('…') || gap.is_empty() && is_alone) =>
                    {
                        (gap, ".")
                    }
                    _ => (gap, ""),
                };
                text.push_str(match fillers && start > 0 {
                    true => joint(before, gap, lang, keeps_comma(spoken, &said, start - 1, i)),
                    false => before,
                });
                text.push_str(dot);
                let starts_sentence = start == 0 || said[start].new_sentence;
                let mut letters = word.chars();
                match letters.next() {
                    // "iPhone" and ".gitignore" keep their small letter.
                    Some(first)
                        if said[start].capital
                            && starts_sentence
                            && dot.is_empty()
                            && !letters.as_str().contains(char::is_uppercase) =>
                    {
                        text.extend(first.to_uppercase());
                        text.push_str(letters.as_str());
                    }
                    _ => text.push_str(word),
                }
            }
        }
        i += 1;
    }
    if text.is_empty() {
        return text;
    }
    let ending = said.last().map_or("", |last| &spoken[last.end..]);
    let before = gone.map_or("", |(start, _)| gap_before(spoken, &said, start));
    text.push_str(if ends_sentence(before) {
        before
    } else {
        ending
    });
    text.trim().to_owned()
}

/// What a user says for a new line, as tokens, and what is typed for it.
const LINE_BREAKS_JA: &[(&[&str], &str)] = &[(&["改", "行"], "\n"), (HOMOPHONE_JA, "\n")];
const LINE_BREAKS_EN: &[(&[&str], &str)] = &[
    (&["new", "line"], "\n"),
    (&["newline"], "\n"),
    (&["new", "paragraph"], "\n\n"),
];
/// Whisper writes it for 「改行」, also now and then with [`line_break_terms`]. It is a word of its own, so it
/// counts only as a whole sentence, and not in 「起業、開業、独立」.
const HOMOPHONE_JA: &[&str] = &["開", "業"];

/// The terms that Whisper needs to write the words of [`typed_text`] as they are meant.
pub fn line_break_terms(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Ja => &["改行"],
        Lang::En => &[],
    }
}

/// What is typed for a [`spoken_text`]: [`tidy_text`], and with `breaks_lines` a new line where the user said
/// 「改行」, "new line" or "new paragraph" with a pause on both sides.
fn typed_text(spoken: &str, lang: Lang, breaks_lines: bool) -> String {
    if !breaks_lines {
        return tidy_text(spoken, lang);
    }
    let breaks = match lang {
        Lang::Ja => LINE_BREAKS_JA,
        Lang::En => LINE_BREAKS_EN,
    };
    let (mut out, mut rest) = (String::new(), spoken);
    let mut new_sentence = true;
    // Anew after each line, or two commands count as one that was corrected.
    while let Some(command) = next_line_break(rest, new_sentence, lang, breaks) {
        out.push_str(&without_slips(&rest[..command.start], lang));
        let pause = command.pause.trim_end();
        // "Hi John," keeps its comma, 「田中様、」 only has one for the pause.
        out.push_str(match lang {
            Lang::Ja => pause.trim_end_matches(['、', '，', ',']),
            Lang::En => pause,
        });
        out.push_str(command.typed);
        rest = &rest[command.goes_on..];
        new_sentence = command.new_sentence;
    }
    if rest.len() == spoken.len() {
        return tidy_text(spoken, lang);
    }
    out + &without_slips(rest, lang)
}

struct LineBreak {
    /// Where the last word before it ends, in bytes, and where the text goes on.
    start: usize,
    goes_on: usize,
    /// What stands before it without the fillers.
    pause: String,
    typed: &'static str,
    /// Whether a full stop stands behind it.
    new_sentence: bool,
}

/// The first place where the user says one of `breaks` as a command: with a pause on both sides. Fillers beside it
/// do not count, as in "John, um new line, uh, thanks". `new_sentence`: whether `text` begins one.
fn next_line_break(
    text: &str,
    new_sentence: bool,
    lang: Lang,
    breaks: &[(&'static [&'static str], &'static str)],
) -> Option<LineBreak> {
    let said = tokens(text);
    let cuts = cuts(text, &said, lang);
    let filler = |at: usize| cuts.get(at)?.as_ref().filter(|cut| cut.filler);
    let gap = |at: usize| {
        let start = at.checked_sub(1).map_or(0, |before| said[before].end);
        &text[start..said.get(at).map_or(text.len(), |token| token.start)]
    };
    let command_at = |i: usize, &(words, typed): &(&'static [&'static str], &'static str)| {
        let end = i + words.len();
        let same = end <= said.len()
            && (i..end).all(|j| said[j].text == words[j - i] && (j == i || !said[j].pause));
        if !same || said[i].quoted {
            return None;
        }
        let mut first = i;
        while let Some(at) = (0..first).find(|&at| filler(at).is_some_and(|cut| cut.end == first)) {
            first = at;
        }
        let mut next = end;
        while let Some(cut) = filler(next) {
            next = cut.end;
        }
        let (ends, starts) = match words == HOMOPHONE_JA {
            true => ("。", "。"),
            // "New line?" is a question.
            false => ("、。，．,.!?！？:：", "、。，．,.!！"),
        };
        let closing = ['」', '』', '”', '’', '"', ')', '）'];
        let paused_before = first == 0 && (new_sentence || words != HOMOPHONE_JA)
            || (first..=i).any(|at| {
                gap(at)
                    .trim_end()
                    .trim_end_matches(closing)
                    .ends_with(|c| ends.contains(c))
            });
        // What the pause after token `at - 1` leaves for the next word: ".NET" and ".5" keep their dot.
        let own = |at: usize| match said.get(at) {
            Some(_) => gap(at).strip_suffix('.').unwrap_or(gap(at)),
            None => gap(at),
        };
        let marks = |at: usize| own(at).trim_start().starts_with(|c| starts.contains(c));
        let last = next == said.len() && gap(next).trim().is_empty();
        let right_after = own(end).trim_start();
        let paused_after = marks(end)
            || (right_after.is_empty() || right_after.starts_with('…'))
                && (last || (end + 1..=next).any(marks));
        if !paused_before || !paused_after {
            return None;
        }
        let pause = (first..=i).map(gap).fold(String::new(), |before, after| {
            match before.trim().is_empty() {
                true => after.to_owned(),
                false => joint(&before, after, lang, true).to_owned(),
            }
        });
        let after = own(end);
        let rest =
            after.trim_start_matches(|c: char| starts.contains(c) || c == '…' || c.is_whitespace());
        let taken = &after[..after.len() - rest.len()];
        Some(LineBreak {
            start: first.checked_sub(1).map_or(0, |before| said[before].end),
            goes_on: said[end - 1].end + taken.len(),
            new_sentence: ends_sentence(taken),
            pause: if first == 0 { String::new() } else { pause },
            typed,
        })
    };
    (0..said.len()).find_map(|i| breaks.iter().find_map(|words| command_at(i, words)))
}

/// What stands between two words after the fillers between them are gone. `before` and `after` are
/// the pauses around the fillers.
fn joint<'a>(before: &'a str, after: &'a str, lang: Lang, keeps_comma: bool) -> &'a str {
    if ends_sentence(before) {
        before
    } else if ends_sentence(after) {
        after
    } else if lang == Lang::En {
        // Whisper puts a filler between two commas. "Yes, um, that works" keeps one of them,
        // "we should, um, go" none.
        match before.trim() == "," && after.trim() == "," && !keeps_comma {
            true => " ",
            false => before,
        }
    } else if before.trim().is_empty() {
        after
    } else {
        before
    }
}

/// Whether a comma belongs between two English words that had a filler between them. Without a sign for
/// one there is none: in 800,000 places of public sentences without fillers, only 5% had a comma.
fn keeps_comma(spoken: &str, said: &[Token], before: usize, after: usize) -> bool {
    let is_in = |i: usize, words: &[&str]| words.contains(&said[i].text.as_str());
    let starts_sentence = before == 0 || said[before].new_sentence;
    // "Eggs, um, milk, and bread."
    let list = (after + 1..said.len())
        .take(LONGEST_ITEM)
        .take_while(|&i| {
            // After "..." a capital letter starts a sentence.
            let gap = gap_before(spoken, said, i);
            let starts = said[i].capital && gap.contains(['.', '…']);
            !starts && !ends_sentence(gap)
        })
        .find(|&i| said[i].pause)
        .is_some_and(|i| is_in(i, &["and", "or"]));
    // "It is late, um, she left" and "it is late, you know, we should go".
    let word = &said[before].text;
    let goes_on = [STUTTERS_EN, CLAUSE_STUTTERS_EN, GOES_ON_EN]
        .iter()
        .any(|words| is_in(before, words))
        || ["'s", "'m", "'re", "'ll", "'d", "'ve"]
            .iter()
            .any(|end| word.ends_with(end));
    let subject = said[after].text.split('\'').next().unwrap_or_default();
    let new_clause = CLAUSE_STUTTERS_EN.contains(&subject) || matches!(subject, "it" | "you");
    let says_you_know = said[before + 1..after]
        .iter()
        .any(|word| word.text == "know");
    starts_sentence && is_in(before, COMMA_AFTER_EN)
        || is_in(before, DAYS_EN)
        || is_in(after, COMMA_BEFORE_EN)
        || !goes_on && (list || new_clause || says_you_know)
}

fn ends_sentence(gap: &str) -> bool {
    gap.contains(|c| ENDS_SENTENCE.contains(half(c))) && !gap.contains("..")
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
    /// A hyphen stands right before it, which may be a minus.
    hyphen: bool,
    /// It stands in quotation marks. There every word is meant.
    quoted: bool,
    capital: bool,
    /// "UM" is a university and no "um".
    acronym: bool,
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
    // Open 「 and “, and whether a " or a single quote is open.
    let (mut open, mut double, mut single) = (0_usize, false, false);
    // "'til" has no closing quote.
    let closes = |i: usize| {
        "'’".contains(chars[i].1)
            && i > 0
            && chars[i - 1].1.is_alphanumeric()
            && chars
                .get(i + 1)
                .is_none_or(|next| !next.1.is_alphanumeric())
    };
    let inches = |i: usize| {
        i > 0
            && chars[i - 1].1.is_ascii_digit()
            && chars
                .get(i + 1)
                .is_none_or(|next| !next.1.is_alphanumeric())
    };
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_whitespace() || PUNCTUATION.contains(c) {
            pause |= !c.is_whitespace();
            new_sentence |= ENDS_SENTENCE.contains(c);
            match c {
                '「' | '『' | '“' => open += 1,
                '」' | '』' | '”' => open = open.saturating_sub(1),
                // 5" is a length, and "my parents'" opens nothing.
                '"' if !double && inches(i) => {}
                '"' => double = !double,
                '\'' | '‘' if !single && !(i > 0 && in_word(chars[i - 1].1)) => {
                    single = (i + 1..chars.len()).any(closes)
                }
                '\'' | '’' => single = false,
                _ => {}
            }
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
            hyphen: first > 0 && chars[first - 1].1 == '-',
            quoted: open > 0 || double || single,
            capital: c.is_uppercase(),
            acronym: chars[first..i]
                .iter()
                .filter(|(_, c)| c.is_uppercase())
                .count()
                > 1,
        });
        (pause, new_sentence) = (false, false);
    }
    out
}

const ENDS_SENTENCE: &str = "。.!?";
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

/// A piece of the spoken text that goes. It starts at the token it is listed under.
struct Cut {
    end: usize,
    filler: bool,
}

/// Where the fillers end that start at each token. The words of `paused` need a pause on both sides.
fn filler_ends(said: &[Token], always: &[&str], paused: &[&str], lang: Lang) -> Vec<Vec<usize>> {
    let pause_at = |i: usize| said.get(i).is_none_or(|token| token.pause);
    // 「えーとね」 and 「えーっ」 are longer words.
    let whole =
        |end: usize| pause_at(end) || !said[end].starts_with(|c| matches!(c, 'ぁ'..='ゖ' | 'ー'));
    (0..said.len())
        .map(|i| {
            let mut out = Vec::new();
            if said[i].acronym {
                return out;
            }
            let after_word = |i: usize| said[i - 1].starts_with(|c| BEFORE_FILLER_JA.contains(c));
            if lang == Lang::En || said[i].pause || after_word(i) {
                out.extend(ends(said, i, always, lang).filter(|&end| whole(end)));
            }
            // The mm of "5-mm" is a unit.
            if said[i].pause && (i == 0 || !said[i - 1].is_number()) {
                out.extend(ends(said, i, paused, lang).filter(|&end| pause_at(end)));
            }
            // "uh-huh" is a yes, and "so-so" is one word.
            let joined = |i: usize| said.get(i).is_some_and(|token| token.joined);
            out.retain(|&end| !joined(i) && !joined(end));
            out
        })
        .collect()
}

/// The piece that goes, for every token where one starts.
fn cuts(spoken: &str, said: &[Token], lang: Lang) -> Vec<Option<Cut>> {
    let (fillers, paused_fillers, empty_words) = match lang {
        Lang::Ja => (FILLERS_JA, PAUSED_FILLERS_JA, EMPTY_WORDS_JA),
        Lang::En => (FILLERS_EN, PAUSED_FILLERS_EN, EMPTY_WORDS_EN),
    };
    // Every place reached from `at` by leaving out fillers.
    let between = filler_ends(said, fillers, paused_fillers, lang);
    let after_fillers = |at: usize| {
        let mut reached = vec![at];
        let mut next = 0;
        while next < reached.len() {
            for &end in between.get(reached[next]).into_iter().flatten() {
                if !reached.contains(&end) {
                    reached.push(end);
                }
            }
            next += 1;
        }
        reached
    };
    // Quotes, brackets and the minus of "-5" must not get lost, and "Ah!" is no filler.
    let only_pauses = |i: usize| {
        let gap = match said.get(i) {
            Some(_) => gap_before(spoken, said, i),
            None => said.last().map_or("", |last| &spoken[last.end..]),
        };
        let point =
            gap.ends_with(|c| ".,".contains(half(c))) && said.get(i).is_some_and(Token::is_number);
        !point
            && gap
                .chars()
                .all(|c| c.is_whitespace() || "、,。.…".contains(half(c)))
    };

    let mut cuts: Vec<Option<Cut>> = (filler_ends(said, fillers, empty_words, lang).into_iter())
        .enumerate()
        .map(|(i, ends)| {
            let end = ends.into_iter().max().filter(|&end| only_pauses(end))?;
            // A bracket or a colon before it would get lost.
            let pause = (gap_before(spoken, said, i).chars())
                .all(|c| c.is_whitespace() || "、,。.…!?".contains(half(c)));
            (pause && !said[i].quoted).then_some(Cut { end, filler: true })
        })
        .collect();
    let stutters: Vec<(usize, usize)> = (0..said.len())
        .filter_map(|i| Some((i, stutter_end(said, i, lang, &after_fillers)?)))
        .collect();
    // 「田中さん、えー、中田さんに」 may be a correction without a "no wait". Without the filler it
    // would read as a list, so the filler stays. So does the one in "one, um, one".
    for word_end in 1..said.len() {
        for next in after_fillers(word_end) {
            if next <= word_end || next == said.len() {
                continue;
            }
            // One equal Japanese character says nothing.
            let twice = (lang == Lang::En || said[next].is_number())
                && same_words(said, word_end - 1, next, 1)
                && !stutters.iter().any(|&(_, end)| end == next);
            if twice || !mistakes(said, word_end, next, false, lang, &after_fillers).is_empty() {
                cuts[word_end..next].fill_with(|| None);
            }
        }
    }
    let mut set = |start: usize, end: usize| {
        let longer = cuts[start]
            .as_ref()
            .is_none_or(|cut| cut.filler || cut.end < end);
        let nothing_else =
            (start + 1..end).all(|i| said[i].joined || only_pauses(i)) && only_pauses(end);
        if longer && nothing_else && !said[start].quoted {
            cuts[start] = Some(Cut { end, filler: false });
        }
    };
    for (start, end) in stutters {
        set(start, end);
    }
    // "A, uh, no wait, B": i is where the "no wait" starts.
    for i in 0..said.len() {
        for (correction_end, everyday) in corrections(said, i, lang) {
            for end in after_fillers(correction_end) {
                if end >= said.len() {
                    continue;
                }
                for mistake_end in i.saturating_sub(LONGEST_MISTAKE)..=i {
                    if mistake_end == 0 || !after_fillers(mistake_end).contains(&i) {
                        continue;
                    }
                    // People stop when they notice a mistake. 「本人じゃない人」 is none, and
                    // 「キキョウ科じゃなくてリンドウ科」 is meant like that.
                    let stopped = said[mistake_end..=i].iter().any(|token| token.pause);
                    if lang == Lang::Ja && !stopped {
                        continue;
                    }
                    for (start, new_end) in
                        mistakes(said, mistake_end, end, everyday, lang, &after_fillers)
                    {
                        if takes_its_place(said, end..new_end, lang)
                            && !said[start + 1..=end].iter().any(|token| token.new_sentence)
                        {
                            set(start, end);
                        }
                    }
                }
            }
        }
    }
    cuts
}

/// Where the second copy starts, if the words at `i` were started twice.
///
/// "OK, OK" and 「設定、設定！」 are meant, and in "when she uses it, it makes a noise" two clauses
/// meet. So only a copy that cannot stand alone counts, or one with a filler after it.
fn stutter_end(
    said: &[Token],
    i: usize,
    lang: Lang,
    after_fillers: &dyn Fn(usize) -> Vec<usize>,
) -> Option<usize> {
    // 「京、京」 in 「東京、京都」 is no repeat.
    if !starts_word(said, i) {
        return None;
    }
    (1..=LONGEST_REPEAT.min((said.len() - i) / 2))
        // "five five" may be two digits of one number, "Bora Bora" is a name, and "not not" means
        // something else than "not".
        .take_while(|&len| {
            let last = i + len - 1;
            !said[last].is_number() && said[last].text != "not" && !is_name(said, last)
        })
        .filter(|&len| ends_word(said, i + len))
        .flat_map(|len| {
            after_fillers(i + len)
                .into_iter()
                .map(move |next| (len, next))
        })
        .filter(|&(len, next)| {
            same_words(said, i, next, len)
                && ends_word(said, next + len)
                && !said[next].joined
                && !said[i + 1..=next].iter().any(|token| token.new_sentence)
                // "My, my, what a day": the second one has to go on.
                && (lang == Lang::Ja
                    || len > 1
                    || said
                        .get(next + 1)
                        .is_some_and(|after| !after.pause || after.text == said[i].text))
                // "Will will send it", but "The the parser" starts a sentence. "A, a B" are grades.
                && (0..len).all(|k| {
                    said[i + k].capital == said[next + k].capital
                        || k == 0
                            && (i == 0 || said[i].new_sentence)
                            && !(said[i].text == "a" && said[i + 1].pause)
                            && (len > 1 || cannot_stand_alone(&said[i..=i + 1], lang))
                })
                && (next > i + len || cannot_stand_alone(&said[i..=next], lang))
        })
        .map(|(_, next)| next)
        .max()
}

/// Whether nobody says these words and stops there. The last token is the one after them.
fn cannot_stand_alone(words: &[Token], lang: Lang) -> bool {
    let Some((next, words)) = words.split_last() else {
        return false;
    };
    match (lang, words) {
        (Lang::En, [word]) => {
            let text = word.text.as_str();
            STUTTERS_EN.contains(&text)
                || (word.pause || !next.pause) && CLAUSE_STUTTERS_EN.contains(&text)
        }
        (Lang::En, _) => false,
        // 「そ、それは」, but 「ひとつひとつ」 is one word.
        (Lang::Ja, [kana]) => next.pause && kana.is_hiragana(),
        // 「私が、私が行きます」, 「その、その機能」
        (Lang::Ja, _) => {
            let (stem, ending) = split_ending(words);
            next.pause
                && (["その", "この", "あの"].contains(&ending.as_str())
                    || !stem.is_empty()
                        && ["は", "が", "を", "へ", "の"].contains(&ending.as_str()))
        }
    }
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
fn corrections(said: &[Token], at: usize, lang: Lang) -> Vec<(usize, bool)> {
    let (always, everyday) = match lang {
        Lang::Ja => (CORRECTIONS_JA, EVERYDAY_CORRECTIONS_JA),
        Lang::En => (CORRECTIONS_EN, EVERYDAY_CORRECTIONS_EN),
    };
    let paused = match lang {
        Lang::Ja => PAUSED_CORRECTIONS_JA,
        Lang::En => &[],
    };
    let pause_at = |&end: &usize| said.get(end).is_none_or(|token| token.pause);
    ends(said, at, always, lang)
        .chain(ends(said, at, paused, lang).filter(pause_at))
        .map(|end| (end, false))
        .chain(ends(said, at, everyday, lang).map(|end| (end, true)))
        .collect()
}

/// Where the A of "A, no wait, B" can start and where the B then ends, if the A ends at `end` and the B
/// starts at `correction`.
///
/// The B replaces one word of the A with another one of the same kind and says all others again. A
/// word that it does not say again is no part of the A: 「来週の水曜、いや木曜」 is still about 来週.
fn mistakes(
    said: &[Token],
    end: usize,
    correction: usize,
    everyday: bool,
    lang: Lang,
    after_fillers: &dyn Fn(usize) -> Vec<usize>,
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    // 「訂正案」 is one word.
    if !starts_word(said, correction) {
        return out;
    }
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
        // Whether the 6 of "-5, no wait, 6" is below zero too is not clear.
        let minus = |i: usize| said.get(i).is_some_and(|token| token.hyphen);
        if minus(word) != minus(new_word) || (word == start && belongs_to_more(said, word, lang)) {
            continue;
        }
        // 「水曜の10時、いや木曜の10時」: the rest comes right after the new word.
        // "Monday is fine, actually Tuesday is fine": after an everyday word both can be meant.
        let new_word_end = next_word(said, new_word, said.len());
        let new_end = if word_end == end {
            Some(new_word_end)
        } else if everyday {
            None
        } else {
            let rest = end - word_end;
            (after_fillers(new_word_end).into_iter())
                .find(|&i| same_words(said, word_end, i, rest))
                .map(|i| i + rest)
        };
        let Some(new_end) = new_end else {
            continue;
        };
        if !same_kind(said, word..word_end, new_word, everyday, lang) {
            continue;
        }
        out.push((start, new_end));
        // 「5人で、5人じゃなくて6人で」
        let len = end - start;
        for particle in 0..=2 {
            if said[start].pause && start >= len + particle {
                let copy = start - len - particle;
                if starts_word(said, copy)
                    && same_words(said, copy, start, len)
                    && said[copy + len..start].iter().all(Token::is_hiragana)
                {
                    out.push((copy, new_end));
                }
            }
        }
    }
    out
}

/// Whether the text goes on after the new words as it would after the old ones. In
/// 「火曜、すみません、水曜は無理です」 and "at 3, actually 2 people can't come" the new word starts a
/// statement of its own.
fn takes_its_place(said: &[Token], new: Range<usize>, lang: Lang) -> bool {
    let pause_at = |i: usize| said.get(i).is_none_or(|token| token.pause);
    match lang {
        Lang::En => {
            let is_clock = |i: usize| CLOCK_EN.contains(&said[i].text.as_str());
            let mut end = new.end;
            let number = said[end - 1].is_number() || said[end - 1].is_sign();
            if number && !pause_at(end) && is_clock(end) {
                end += 1;
            }
            let after = match number || is_clock(end - 1) {
                true => AFTER_NUMBER_EN,
                false => AFTER_WORD_EN,
            };
            pause_at(end) || after.contains(&said[end].text.as_str())
        }
        Lang::Ja => {
            let last = (new.clone().rev())
                .find(|&i| starts_word(said, i))
                .unwrap_or(new.start);
            let (_, ending) = split_ending(&said[last..next_word(said, last, said.len())]);
            let ending = without_title(&ending).unwrap_or(&ending);
            let particle = ENDINGS_JA
                .iter()
                .any(|particle| !particle.is_empty() && ending.starts_with(particle));
            ending.is_empty() || particle && !ending.contains(['は', 'が', 'も'])
        }
    }
}

/// What follows the 「さん」 in 「さんに」.
fn without_title(ending: &str) -> Option<&str> {
    TITLES_JA
        .iter()
        .find_map(|title| ending.strip_prefix(title))
}

/// Whether the word at `i` is only a part of what the B may replace: "minus five", "two or three",
/// 「5、6人」.
fn belongs_to_more(said: &[Token], i: usize, lang: Lang) -> bool {
    let before: &[&str] = match lang {
        Lang::Ja => &["マイナス", "か"],
        Lang::En => &["minus", "negative", "or"],
    };
    if said[i].pause {
        return i > 0 && said[i].is_number() && said[i - 1].is_number();
    }
    (i.saturating_sub(4)..i).any(|at| ends(said, at, before, lang).any(|end| end == i))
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
/// only numbers and days of the week count.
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
    let numbers = |word: Range<usize>| word.take_while(|&i| said[i].is_number()).count();
    let (a_numbers, b_numbers) = (numbers(first..a.end), numbers(second..b.end));
    if a_numbers > 0 || b_numbers > 0 {
        // The "six" of "twenty five, no wait, six" may be 26. The rest is the % of "5%".
        return a_numbers > 0
            && b_numbers >= a_numbers
            && as_long(
                &said[first..first + a_numbers],
                &said[second..second + b_numbers],
                Lang::En,
            )
            && keeps_unit(&said[first + a_numbers - 1], &said[second + b_numbers - 1])
            && same_words(
                said,
                first + a_numbers,
                second + b_numbers,
                a.end - first - a_numbers,
            );
    }
    let is_day = |i: usize| DAYS_EN.contains(&said[i].text.as_str());
    // The B may replace all of "Bob Smith".
    let last_name = first > 0 && said[first - 1].capital && !said[first].pause;
    // "Ask Bob, no wait, OK."
    let two_names = is_name(said, first)
        && is_name(said, second)
        && said[first].acronym == said[second].acronym;
    same_words(said, first + 1, second + 1, a.end - first - 1)
        && is_day(first) == is_day(second)
        && (is_day(first) || (!everyday && !last_name && two_names))
}

fn same_kind_ja(a: &[Token], b: &[Token], everyday: bool) -> bool {
    // 「3-4時」 is a range.
    if a.iter().chain(b).any(|token| token.joined) {
        return false;
    }
    let (a, a_ending) = split_ending(a);
    let (b, b_ending) = split_ending(b);
    let (a_title, b_title) = (without_title(&a_ending), without_title(&b_ending));
    let (Some(a_last), Some(b_last)) = (a.last(), b.last()) else {
        return false;
    };
    if !ENDINGS_JA.contains(&a_title.unwrap_or(&a_ending)) {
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
        // 「6日」 is no short way to say 「26日」, but 「6年」 may be 1996.
        let is_date_or_time = (a.get(a_digits)).is_some_and(|unit| "時分月日".contains(&unit.text));
        return a_digits > 0
            && b_digits > 0
            && (is_date_or_time
                || keeps_unit(&a[a_digits - 1], &b[b_digits - 1])
                    && as_long(&a[..a_digits], &b[..b_digits], Lang::Ja))
            && same_unit(&a[a_digits..], &b[b_digits..]);
    }
    if a.len() == 1 && b.len() == 1 && !a_last.is_japanese() && !b_last.is_japanese() {
        return !everyday; // "index.ts" and "main.ts"
    }
    let same_last = a_last.is_kanji() && a_last.text == b_last.text;
    short && same_last && (!everyday || a_last.text == "曜")
}

/// Whether the number `b` has as many digits as `a`. The 6 of "25, no wait, 6" may be 26. Nothing
/// can replace a part of a number that is one word, such as "ten", and "1:30" is a whole time.
fn as_long(a: &[Token], b: &[Token], lang: Lang) -> bool {
    let digits = |token: &Token| -> String {
        (token.text.chars())
            .filter(|c| c.is_ascii_digit())
            .collect()
    };
    let one_word = |token: &Token| {
        let longest = if lang == Lang::Ja { 10 } else { 20 };
        let digits = digits(token);
        token.text.starts_with(&digits)
            && (digits.parse::<u8>())
                .is_ok_and(|number| number <= longest || number < 100 && number % 10 == 0)
    };
    let length = |token: &Token| digits(token).len().max(1);
    let shortest: usize = a
        .iter()
        .map(|token| if one_word(token) { 1 } else { length(token) })
        .sum();
    let is_time = |number: &[Token]| number.iter().any(|token| token.text.contains(':'));
    is_time(a) && is_time(b) || b.iter().map(length).sum::<usize>() >= shortest
}

/// Whether nothing of "5k", "9am" or 「5万」 gets lost with the new number. In "5k, no wait, 6" it
/// may be 6k.
fn keeps_unit(a: &Token, b: &Token) -> bool {
    let ends_with_unit = |token: &Token| {
        (token.text.chars().next()).is_some_and(|c| c.is_ascii_digit())
            && token.text.ends_with(char::is_alphabetic)
    };
    (!ends_with_unit(a) || ends_with_unit(b)) && (!"百千万".contains(&a.text) || a.text == b.text)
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
    if said[i].joined {
        return false; // "twenty-five" is one word.
    }
    if i == 0 || said[i].pause {
        return true;
    }
    let (before, token) = (&said[i - 1], &said[i]);
    if before.is_sign() || token.is_sign() {
        return !before.is_sign() && token.starts_with(|c| "¥￥$€£#@".contains(c));
    }
    if !token.is_japanese() {
        return !continues_number(said, i);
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

/// Whether this token belongs to the number before it: "twenty five", "a hundred and five",
/// "three point five".
fn continues_number(said: &[Token], i: usize) -> bool {
    let before = |back: usize| {
        i.checked_sub(back)
            .filter(|_| !said[i + 1 - back].pause || said[i + 1 - back].joined)
            .map(|i| &said[i])
    };
    let large = |token: &Token| {
        ["hundred", "thousand", "million", "billion"].contains(&token.text.as_str())
    };
    said[i].is_number()
        && before(1).is_some_and(|token| match token.text.as_str() {
            "a" => true,
            "point" => before(2).is_some_and(Token::is_number),
            "and" => before(2).is_some_and(large),
            _ => token.is_number(),
        })
}

/// Whether a word can end before this token.
fn ends_word(said: &[Token], i: usize) -> bool {
    said.get(i)
        .is_none_or(|token| token.is_hiragana() || starts_word(said, i))
}

fn is_japanese(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '！'..='～')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Segment;

    #[track_caller]
    fn typed(lang: Lang, cases: &[(&str, &str)]) {
        for (spoken, expected) in cases {
            assert_eq!(tidy_text(spoken, lang), *expected, "{spoken}");
        }
    }

    #[track_caller]
    fn stay(lang: Lang, cases: &[&str]) {
        for spoken in cases {
            assert_eq!(tidy_text(spoken, lang), *spoken);
        }
    }

    #[test]
    fn a_line_ends_where_the_user_says_so() {
        for (lang, said, typed) in [
            // As Whisper wrote them from a synthetic voice.
            (
                Lang::Ja,
                "田中様、改行。お世話になっております。改行。来週の件です。",
                "田中様\nお世話になっております。\n来週の件です。",
            ),
            (
                Lang::Ja,
                "ありがとうございます。改行。改行。それでは。",
                "ありがとうございます。\n\nそれでは。",
            ),
            (
                Lang::Ja,
                "電車で行きます。開業。少し遅れます。",
                "電車で行きます。\n少し遅れます。",
            ),
            (Lang::Ja, "改行。「はい」です。改行", "\n「はい」です。\n"),
            (
                Lang::Ja,
                "田中様、えー、改行、えっと、お世話になっております。",
                "田中様\nお世話になっております。",
            ),
            (
                Lang::En,
                "Hi John, um, new line, uh, thanks for the slides.",
                "Hi John,\nthanks for the slides.",
            ),
            (Lang::En, "New line. .NET is great.", "\n.NET is great."),
            (
                Lang::En,
                "Hello, new line um, .NET is great. We use, um, .NET.",
                "Hello,\n.NET is great. We use .NET.",
            ),
            (
                Lang::En,
                "Um, .gitignore is missing. Done. Um, .env is missing.",
                ".gitignore is missing. Done. .env is missing.",
            ),
            (
                Lang::Ja,
                "えーと、.NETを使います。はい。えーと、.NETです。",
                ".NETを使います。はい。.NETです。",
            ),
            (
                Lang::Ja,
                "えーと.NETを使います。はい。えーと.NETです。",
                ".NETを使います。はい。.NETです。",
            ),
            (
                Lang::En,
                "Um,.gitignore is missing. Um….env is missing.",
                ".gitignore is missing. .env is missing.",
            ),
            (
                Lang::En,
                "Um, .NET's collector is fast. Um, .DS_Store is there.",
                ".NET's collector is fast. .DS_Store is there.",
            ),
            // These dots belong to the pause.
            (Lang::Ja, "はい.えーと.Zoomです。", "はい.Zoomです。"),
            (Lang::Ja, "えーと.Zoomを開いて。", "Zoomを開いて。"),
            (Lang::Ja, "えーと.iPhoneを開いて。", "iPhoneを開いて。"),
            (Lang::En, "Um….the plan is ready.", "The plan is ready."),
            (Lang::Ja, "えーと….明日は休みです。", "明日は休みです。"),
            (Lang::En, "Um….The plan is ready.", "The plan is ready."),
            (Lang::Ja, "えーと...Zoomです。", "Zoomです。"),
            (Lang::En, "Um... Zoom is open. Um. It works.", "Zoom is open. It works."),
            (
                Lang::En,
                "Hi John, um new line, thanks. New line. Um.",
                "Hi John,\nthanks.\n",
            ),
            (
                Lang::Ja,
                "えーと、改行、田中様，改行，はい。えー改行。次です。",
                "\n田中様\nはい。\n次です。",
            ),
            (Lang::Ja, "「はい。」改行。次です。", "「はい。」\n次です。"),
            (
                Lang::Ja,
                "起業、改行、開業、改行、独立を支援します。",
                "起業\n開業\n独立を支援します。",
            ),
            (
                Lang::En,
                "Hi John, um new line, uh, thanks. Bye, new line um, John",
                "Hi John,\nthanks. Bye,\nJohn",
            ),
            (
                Lang::Ja,
                "件名は「会議」、改行。資料（最新版）、改行。以下の通り：改行。田中様、改行…えっと、次です。",
                "件名は「会議」\n資料（最新版）\n以下の通り：\n田中様\n次です。",
            ),
            (Lang::Ja, "起業、改行、開業", "起業\n開業"),
            (Lang::Ja, "起業、改行、開業。次です。", "起業\n開業。次です。"),
            (
                Lang::Ja,
                "ありがとう。改行。えっと改行。次です。",
                "ありがとう。\n\n次です。",
            ),
            (
                Lang::Ja,
                "お願いします、えー。改行。次です。えー、開業。田中様、えー…改行。はい。",
                "お願いします。\n次です。\n田中様\nはい。",
            ),
            (
                Lang::En,
                "Hi John um, new line. Um, the plan is ready.",
                "Hi John,\nThe plan is ready.",
            ),
            (
                Lang::En,
                "My parents' house, new line, my friends' house.",
                "My parents' house,\nmy friends' house.",
            ),
            (
                Lang::En,
                "A 5\" pipe, new line, a 6\" pipe, new line, tape",
                "A 5\" pipe,\na 6\" pipe,\ntape",
            ),
            (
                Lang::En,
                "He said \"let's go.\" New line! Change this, new line, main.ts",
                "He said \"let's go.\"\nChange this,\nmain.ts",
            ),
            (
                Lang::En,
                "Hi John, new line, thanks for the slides.",
                "Hi John,\nthanks for the slides.",
            ),
            (
                Lang::En,
                "We need three things: New Line, Paper, New Line, Pens,",
                "We need three things:\nPaper,\nPens,",
            ),
            (
                Lang::En,
                "See you. New paragraph. Newline. iPhone sales, new line.",
                "See you.\n\n\niPhone sales,\n",
            ),
        ] {
            assert_eq!(typed_text(said, lang, true), typed);
        }
        for (lang, said) in [
            (Lang::Ja, "この段落の後で改行してください。"),
            (Lang::Ja, "改行の位置がおかしいです。"),
            (Lang::Ja, "新しい店が来月開業します。場所は駅前です。"),
            (Lang::Ja, "ボタンの名前は「改行」です。"),
            (Lang::Ja, "起業、開業、独立を支援します。"),
            (Lang::Ja, "来月です。開業？すごいですね。"),
            (Lang::Ja, "田中様（改行）お世話になります。"),
            (Lang::Ja, "ここは改行？はい。"),
            (Lang::En, "We launched a brand-new line."),
            (Lang::En, "New line-up for Friday."),
            (Lang::En, "See this. New line .5 percent."),
            (
                Lang::En,
                "We opened a new line of products. It is new, line by line.",
            ),
            (Lang::En, "The key is called \"New line\"."),
            (Lang::En, "it is late.   ok"),
        ] {
            assert_eq!(typed_text(said, lang, true), said);
        }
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
        let transcript = Transcript {
            language: None,
            segments: vec![
                segment("Thank you."),
                segment("See you."),
                segment("では。"),
            ],
        };
        assert_eq!(
            spoken_text(&transcript, Lang::Ja),
            "Thank you. See you.では。"
        );
    }

    #[test]
    fn fillers_go() {
        typed(
            Lang::Ja,
            &[
                (
                    "えーと、明日の会議は、えー、3時からです。",
                    "明日の会議は、3時からです。",
                ),
                (
                    "あのー、えっと、READMEのところに、Node 20以上が必要って書いて。",
                    "READMEのところに、Node 20以上が必要って書いて。",
                ),
                ("今日はえーと雨です", "今日は雨です"),
                ("あの、すみません。", "すみません。"),
                ("なんか、まあ、いいと思う", "いいと思う"),
                (
                    "いいですね、えー。次は水曜です。",
                    "いいですね。次は水曜です。",
                ),
                ("えーと、えーと、はい", "はい"),
                ("行きます。まあ、すぐ戻ります。", "行きます。すぐ戻ります。"),
                ("えーとREADMEを直して", "READMEを直して"),
            ],
        );
        typed(
            Lang::En,
            &[
                ("Um, the meeting is at three.", "The meeting is at three."),
                (
                    "We met on Monday, um, the third.",
                    "We met on Monday, the third.",
                ),
                ("Yes, uh, that works.", "Yes, that works."),
                ("We should, um, go.", "We should go."),
                ("But, you know, I like it.", "But I like it."),
                ("It's, like, five dollars.", "It's five dollars."),
                (
                    "We need eggs, uh, milk and bread.",
                    "We need eggs milk and bread.",
                ),
                (
                    "We need apples, um, orange juice, and bread.",
                    "We need apples, orange juice, and bread.",
                ),
                ("I want, um, a coffee.", "I want a coffee."),
                ("Put it in, uh, the box.", "Put it in the box."),
                ("Can you, uh, check it?", "Can you check it?"),
                ("It's really, uh, important.", "It's really important."),
                ("I don't, um, know.", "I don't know."),
                (
                    "I like it, um, but it is late.",
                    "I like it, but it is late.",
                ),
                ("There is, um, no time.", "There is no time."),
                ("It is late, um, she left.", "It is late, she left."),
                (
                    "I want to go camping, you know, just for a day.",
                    "I want to go camping, just for a day.",
                ),
                ("I uh think so.", "I think so."),
                ("Wait 'til, um, Monday.", "Wait 'til Monday."),
                ("It is, like, fine.", "It is fine."),
                ("Am I? Um... my face gets red.", "Am I? My face gets red."),
                (
                    "That's true. You know, we're old friends.",
                    "That's true. We're old friends.",
                ),
                ("It's dangerous, you know.", "It's dangerous."),
                ("Yes. Um.", "Yes."),
                (
                    "We need eggs, uh, milk, and bread.",
                    "We need eggs, milk, and bread.",
                ),
                ("I want, um, coffee. And cake.", "I want coffee. And cake."),
                (
                    "I want, um, coffee... And cake.",
                    "I want coffee... And cake.",
                ),
                ("I want, um, coffee… And cake.", "I want coffee… And cake."),
                (
                    "We need eggs, um, milk... and bread.",
                    "We need eggs, milk... and bread.",
                ),
                ("Um, iPhone sales are up.", "iPhone sales are up."),
            ],
        );
    }

    #[test]
    fn what_can_be_no_filler_stays() {
        stay(
            Lang::Ja,
            &[
                "手順3\"えーと、はい\"と書く。",
                "あの人に聞いて、あの本も借りてきて。",
                "あのうちに行く。",
                "なんか食べる？",
                "まあまあです。",
                "あ、そうだ。",
                "うん、行きます。",
                "やり方を教えといて。",
                "田中さんに伝えときます。",
                "へえーと思った。",
                "すみませんー、遅れます。",
                "えー！本当？",
                "えーっ、本当？",
                "えーとね、明日は休み。",
                "ええとても嬉しい。",
                "「えーと」は消さない。",
                "「あの、えーと、その」と言った。",
                "「部長が『了解』、えー、と言った」と聞いた。",
                "件名は「会議」、えーと。",
                "気温は、えーと、-5度です。",
                "気温は、えーと．5度です。",
                // One of these may be a mistake.
                "田中さん、えー、中田さんに送っといて。",
                "火曜、えっと、えー、水曜の10時に。",
                "部屋は5、えーと6です。",
                "いやー、それはちょっと無理じゃないかな。知らんけど。",
                // Nothing else was said.
                "えーと。",
            ],
        );
        stay(
            Lang::En,
            &[
                "I like it.",
                "Uh-huh, that works.",
                "Well, yes.",
                "Okay, I'll go.",
                "It was so-so.",
                "Take him to the ER.",
                "I study at UM in Ann Arbor.",
                "Cut it to 5 mm.",
                "Cut it to 5-mm.",
                "Ah! That sounds interesting.",
                "Send it to John uh Jane.",
                "It starts at five, um, six.",
                "He said \"um\" twice.",
                "He said \"well, um, fine\" and left.",
                "He said \"well, um, fine.",
                "Step 3 \"well, um, fine\" comes next.",
                "He said 'well, um, fine' and left.",
                "He said \"fine\", um, and left.",
                "Check the docs (README), um, first.",
            ],
        );
    }

    #[test]
    fn a_word_that_was_started_twice_is_typed_once() {
        typed(
            Lang::Ja,
            &[
                ("そ、それは、私が、私が行きます。", "それは、私が行きます。"),
                (
                    "その、その機能は、機能はまだ使えません。",
                    "その機能はまだ使えません。",
                ),
                ("それは、えーと、それは無理。", "それは無理。"),
            ],
        );
        typed(
            Lang::En,
            &[
                ("Refactor the the parser.", "Refactor the parser."),
                (
                    "It handles the uh the empty lines.",
                    "It handles the empty lines.",
                ),
                ("I, I think so.", "I think so."),
                (
                    "It is small, but I I like it.",
                    "It is small, but I like it.",
                ),
                ("The, uh, the parser is slow.", "The parser is slow."),
                ("The the parser is slow.", "The parser is slow."),
                ("We, we should go.", "We should go."),
            ],
        );
    }

    #[test]
    fn a_repetition_that_can_be_meant_stays() {
        stay(
            Lang::Ja,
            &[
                "はい、はい。",
                "本当に、本当に嬉しいです。",
                "ひとつひとつ確認します。",
                "ひとりひとりに配る。",
                "いろいろありました。",
                "東京、京都に行く。",
                "東、東京に行く。",
                "りんご、りんごジュースを買う。",
                "明日は休み、休みの日に行く。",
                "明日は休み。休みの日に行く。",
                "番号は5、5、2です。",
                "番号は5、えー、5、2です。",
                "「そ、それは」と言った。",
                "番号は五、五、二です。",
                "100円、100円、200円",
            ],
        );
        stay(
            Lang::En,
            &[
                "OK, OK, I got it!",
                "Buy apple, apple juice and milk.",
                "When she uses it, it makes a noise.",
                "Thank you, you are so thoughtful.",
                "Sign here, and here, and here we go.",
                "He had had enough.",
                "I know that that is wrong.",
                "Whatever it is it is fine.",
                "It's not not working.",
                "We can stop. Stop by any time.",
                "Will will send it.",
                "Between you and I, I think so.",
                "One, um, one, two.",
                "My, my, look at you.",
                "A, a B and a C.",
                "We flew to Bora Bora.",
                "My number is five five two.",
                "Write \"the the\" in the search box.",
                "Write “look for the the” in the search box.",
                "Type 'the the parser' here.",
            ],
        );
    }

    #[test]
    fn a_settled_correction_goes() {
        typed(
            Lang::Ja,
            &[
                (
                    "えーと、明日の打ち合わせなんですけど、3時から、あ、違う、4時からに変更してもらえますか？",
                    "明日の打ち合わせなんですけど、4時からに変更してもらえますか？",
                ),
                ("山田さんに、じゃない、山本さんに確認します。", "山本さんに確認します。"),
                ("来週の水曜、いや木曜の午前中に予約して。", "来週の木曜の午前中に予約して。"),
                ("来週の水曜、いや来週の木曜に", "来週の木曜に"),
                ("来週水曜、いや木曜に", "来週木曜に"),
                ("水曜日、いや木曜に", "木曜に"),
                ("火曜、あ、ごめん水曜の10時からで。", "水曜の10時からで。"),
                ("明日は10時、いや10時半に来てください。", "明日は10時半に来てください。"),
                ("水曜の10時、いや木曜の10時に", "木曜の10時に"),
                ("3時、いや4時、いや5時に", "5時に"),
                ("3時の会議、いや4時の会議に出る", "4時の会議に出る"),
                ("4時、違う、5時に行くかもしれない", "5時に行くかもしれない"),
                ("3時、やっぱり4時で", "4時で"),
                ("3月10日、いや11日です", "3月11日です"),
                ("三月十日、いや十一日です", "三月十一日です"),
                ("十三時、いや三時です", "三時です"),
                ("割引は50%、いや60%です", "割引は60%です"),
                ("長さは5、いや6kmです", "長さは6kmです"),
                (
                    "気温はマイナス5度、いやマイナス6度です。",
                    "気温はマイナス6度です。",
                ),
                ("文字の大きさは14、じゃなくて15ピクセルに", "文字の大きさは15ピクセルに"),
                ("A案、いやB案でいきましょう。", "B案でいきましょう。"),
                ("東京駅、違う、えーと、品川駅で待ち合わせ。", "品川駅で待ち合わせ。"),
                ("田中さん、いや中田さんに送っといて。", "中田さんに送っといて。"),
                ("田中さんと鈴木さん、いや佐藤さんを呼んで", "田中さんと佐藤さんを呼んで"),
                ("ファイル名はindex.ts、じゃなくてmain.tsです。", "ファイル名はmain.tsです。"),
                ("明日から…いや、今日から頑張る！", "今日から頑張る！"),
                ("15時、いや9時に", "9時に"),
                ("部屋は25、いや30です", "部屋は30です"),
                ("部屋は10、いや9です", "部屋は9です"),
                ("25日、いや6日です", "6日です"),
                ("10人、いや8人です", "8人です"),
                ("1995年、いや1996年です", "1996年です"),
            ],
        );
        typed(
            Lang::En,
            &[
                (
                    "Um, so I think we should, uh, ship it on Tuesday, no wait, Wednesday.",
                    "So I think we should ship it on Wednesday.",
                ),
                (
                    "Let's meet at the station at five, uh, actually make it six thirty.",
                    "Let's meet at the station at six thirty.",
                ),
                (
                    "Please tell John, I mean, Jane that it's ready.",
                    "Please tell Jane that it's ready.",
                ),
                (
                    "ship it on Tuesday no wait Wednesday",
                    "ship it on Wednesday",
                ),
                (
                    "On Monday, sorry, on Thursday at ten.",
                    "On Thursday at ten.",
                ),
                ("It costs $5, no wait, $6 a month.", "It costs $6 a month."),
                (
                    "It costs twenty five, no wait, twenty six.",
                    "It costs twenty six.",
                ),
                (
                    "It costs twenty-five, no wait, twenty-six.",
                    "It costs twenty-six.",
                ),
                ("Let's meet at 3, actually 4 PM.", "Let's meet at 4 PM."),
                ("Let's meet at 10, actually 9.", "Let's meet at 9."),
                ("Let's meet at 12:30, no wait, 1:30.", "Let's meet at 1:30."),
                ("It costs 25, no wait, 30.", "It costs 30."),
                (
                    "We need 10 million, no wait, 9 million.",
                    "We need 9 million.",
                ),
                (
                    "On Tuesday, no wait, Wednesday at ten.",
                    "On Wednesday at ten.",
                ),
                (
                    "We need 5 million, no wait, 6 million.",
                    "We need 6 million.",
                ),
            ],
        );
    }

    /// In each of these the first word may be meant too, or the two are not the same kind of word.
    #[test]
    fn what_can_be_no_correction_stays() {
        stay(
            Lang::Ja,
            &[
                "いや、それは違うと思う。",
                "嫌いじゃなくて、むしろ好きなんだよね。",
                "3時からです。いや、それは違うと思います。",
                "席は8人じゃなくて9人で。",
                "キキョウ科じゃなくてリンドウ科の花です。",
                "動物ではなく、植物です。",
                "メールではなく電話でお願いします。",
                "東京だけ、じゃなくて大阪でも売っている。",
                "本人じゃない人がログインした。",
                "今日じゃない日に行こう。",
                "学生じゃない人も来ました。",
                "MacじゃないPCで開いて。",
                "場所が違う場所に行った。",
                "駅前、違う店に行こう。",
                "この店、違う店にしよう。",
                "A案、違う案にしよう。",
                "A案、訂正案にしよう。",
                "東京駅、違う駅で降りて。",
                "火曜、すみません、水曜は無理です。",
                "3時、いや、4時は会議がある。",
                "3時の会議、いや、4時の会議が中止です。",
                "3時、いや、4時には着く。",
                "火曜、いや、水曜なら空いてる。",
                "先週、ごめん、今週の会議に出る。",
                "A案、やっぱりB案で。",
                "最高じゃない、行こうよ。",
                "明日じゃない？明後日は休み。",
                "火曜、やっぱり水曜も空いてる。",
                "火曜に、やっぱり水曜にも行く。",
                "火曜、いや水曜と木曜も空いてる。",
                "水曜は違う、木曜なら空いてる。",
                "水曜は空いてる、やっぱり木曜は空いてる。",
                "田中さん、すみません、鈴木さんが遅れます。",
                "田中さん、いや、それは無理です。",
                "カレー、やっぱり食べたい。",
                "大阪支店の鈴木部長、いや課長に送って。",
                "東京本社、いや支社に送って。",
                "水曜午前、いや午後に予約。",
                "3時会議室、いや4時に。",
                "3時にきてもらって、いや4時にしてください。",
                "値段は¥500、いや¥600です。",
                "気温は5度、いや-5度です。",
                "3-4時、いや5時に。",
                "気温は-5度、いや6度です。",
                "人口は5万、いや6です。",
                "長さは5km、いや6です。",
                "気温はマイナス5度、いや6度です。",
                "5、6人、いや7人です。",
                "部屋は25、いや6です。",
                "部屋は12、いや6です。",
                "1995年、いや6年です。",
                "席は25番、いや6番です。",
                "部屋は25号、いや6号です。",
                "部屋は二十五、いや六です。",
                "月曜か火曜、いや水曜に。",
                "今日食べ物、いや飲み物を買う。",
                "再来週、いや来週に。",
                "はいやります、今日中に。",
            ],
        );
        stay(
            Lang::En,
            &[
                "Monday is fine, actually Tuesday is fine too.",
                "Monday, no wait, Tuesday works as well.",
                "Monday is fine, actually Tuesday is fine.",
                "Tom, no wait, the meeting is Friday.",
                "Pay Tom twenty dollars, no wait, Sam owes me.",
                "Take the red car, no wait, the blue car.",
                "The meeting is at 3, actually 2 people can't come.",
                "The meeting is at 3, actually 4 PM is better.",
                "We meet on Monday, no wait, Tuesday is a holiday.",
                "Please tell John, I mean, Jane is sick.",
                "Send it to Bob Smith, no wait, Alice.",
                "We ask Bob, no wait, OK, not now.",
                "We meet on Monday, no wait, Bob.",
                "Let's meet at five, wait, oh, it's raining.",
                "It costs twenty five, no wait, twenty six dollars.",
                "I met John on Friday, no wait, I have to go.",
                "Hi John, sorry, I'm late today.",
                "Okay, sorry, Tuesday is fine.",
                "It actually works.",
                // Whether the new number replaces all of the old one is not clear.
                "It costs twenty five, no wait, thirty dollars.",
                "It costs twenty-five, no wait, thirty.",
                "The balance is -5, no wait, 6.",
                "It costs 5k, no wait, 6.",
                "Let's meet at 9am, no wait, 10.",
                "The balance is minus five, no wait, six.",
                "We are two or three, no wait, four.",
                "It costs a hundred and five, no wait, two hundred dollars.",
                "It costs a hundred, no wait, two hundred dollars.",
                "It is three point five, no wait, six.",
                "In nineteen ninety five, no wait, six.",
                "In 1995, no wait, 6.",
                "It costs 25, no wait, 6.",
                "It is 3.5, no wait, 6.",
                "Let's meet at 10:30, no wait, 40.",
            ],
        );
    }

    /// Five minutes of speech must not keep the user waiting.
    #[test]
    fn a_long_text_is_quick() {
        let spoken = "えーと、今日は新しい画面のデザインを見直していました。".repeat(80);
        let expected = "今日は新しい画面のデザインを見直していました。".repeat(80);
        assert_eq!(tidy_text(&spoken, Lang::Ja), expected);
    }
}
