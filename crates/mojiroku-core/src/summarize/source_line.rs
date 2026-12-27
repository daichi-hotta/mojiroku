//! The transcript line that a decision or a to-do comes from (Issue #38). Saved minutes have no
//! times for them, so the line is found by the words they share (ADR-0076).
use super::minutes::split_details;
use super::names::COUNTED;
use crate::Segment;
use icu_normalizer::ComposingNormalizerBorrowed;
use std::collections::{HashMap, HashSet};

/// One turn often spreads over several lines.
const MAX_LINES: usize = 3;
/// What each line after the first costs, so that the shorter of two equal passages wins.
const LINE_COST: f64 = 0.06;
/// Below this share of the item's words, no line is better than a wrong one.
const MIN_SHARED: f64 = 0.2;

/// English words that say nothing about the subject, and `self` and `me`, which the model reads as the
/// name of the microphone's speaker.
const STOP_WORDS: [&str; 38] = [
    "the", "a", "an", "of", "to", "and", "or", "in", "on", "for", "is", "are", "be", "was", "with",
    "as", "at", "by", "it", "that", "this", "will", "we", "i", "you", "do", "not", "no", "from",
    "into", "their", "its", "if", "so", "than", "then", "self", "me",
];

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Digit,
    Latin,
    Hiragana,
    Other,
    None,
}

fn script(c: char) -> Script {
    match c {
        '0'..='9' => Script::Digit,
        'ぁ'..='ゖ' => Script::Hiragana,
        c if !c.is_alphabetic() => Script::None,
        c if c < '\u{250}' => Script::Latin,
        _ => Script::Other,
    }
}

/// The text without `Speaker 3`, `Speakers 1 and 3` and 「話者1と2」, which the model reads, and without
/// `Guest 2` and 「同席者3」, which the minutes have instead: nobody says these labels.
fn without_labels(mut text: String) -> String {
    let after_number = |text: &str| {
        let rest = text.trim_start();
        let end = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        (end.len() < rest.len()).then_some(end.len())
    };
    for (label, joins) in [
        ("speakers", [",", "and", "&"].as_slice()),
        ("speaker", &["and", "&"]),
        ("guest", &["and", "&"]),
        ("in-room", &["and", "&"]),
        ("話者", &["、", "と", "・"]),
        ("相手", &["、", "と", "・"]),
        ("同席者", &["、", "と", "・"]),
    ] {
        let mut from = 0;
        while let Some(at) = text[from..].to_ascii_lowercase().find(label) {
            let at = from + at;
            from = at + label.len();
            let Some(mut left) = after_number(&text[from..]) else {
                continue;
            };
            // Somebody can say 「取引相手2社」.
            if text[text.len() - left..].starts_with(COUNTED) {
                continue;
            }
            // Also the numbers of 「1、2」 and `1, 2, and 3`.
            let join = |rest: &str| {
                let joined = |join: &&str| rest.trim_start().strip_prefix(*join).map(str::len);
                joins.iter().find_map(joined)
            };
            while let Some(mut after) = join(&text[text.len() - left..]) {
                while let Some(next) = join(&text[text.len() - after..]) {
                    after = next;
                }
                let Some(next) = after_number(&text[text.len() - after..]) else {
                    break;
                };
                // The 2 of 「話者1、2月までに」 is a date.
                let unit = text[text.len() - next..].chars().next();
                if unit.is_some_and(|c| script(c) == Script::Other) {
                    break;
                }
                left = next;
            }
            text.replace_range(at..text.len() - left, " ");
            from = at;
        }
    }
    text
}

/// The stem of an English word: `page` and `pages`, `plan` and `planned`, or `copy` and `copies`
/// have the same one. It need not be a word, so `focus` and `focused` may both lose their `s`.
fn stem(word: &str) -> String {
    let cut = |word: &mut String, end: &str| {
        let long = word.chars().count() >= end.len() + 2;
        let cut = long && word.ends_with(end);
        if cut {
            word.truncate(word.len() - end.len());
        }
        cut
    };
    let mut stem = word.to_string();
    if !stem.ends_with("ss") {
        cut(&mut stem, "s");
    }
    let _ = cut(&mut stem, "ing") || cut(&mut stem, "ed");
    while cut(&mut stem, "e") {}
    let mut last = stem.chars().rev();
    if stem.chars().count() > 3 && last.next() == last.next() {
        stem.pop();
    }
    cut(&mut stem, "s");
    if stem.ends_with('y') {
        stem.pop();
        stem.push('i');
    }
    stem.chars().take(6).collect()
}

/// Whether `word` is the end of a word such as `don't`, and not the start of a quote.
fn ends_contraction(before: &[char], word: &str) -> bool {
    matches!(before, [.., letter, '\'' | '’'] if script(*letter) == Script::Latin)
        && ["s", "t", "ll", "re", "ve", "d", "m"].contains(&word)
}

/// Whether a stop word is a name, as in 「A案」, 「プランA」, `option A` and `ask IT`.
fn is_name(before: &[char], run: &[char], after: &[char]) -> bool {
    let japanese = |c: &char| matches!(script(*c), Script::Hiragana | Script::Other);
    let text = |c: &&char| !c.is_whitespace() && !"「」『』()\"'“”‘’".contains(**c);
    let before = before.iter().rfind(text);
    match run {
        [letter] => {
            before.is_some_and(japanese)
                || after.iter().find(text).is_some_and(japanese)
                || *letter == 'A' && before.is_some_and(|c| c.is_alphanumeric())
        }
        _ => run.iter().all(|c| c.is_uppercase()),
    }
}

/// The words that carry the subject: numbers, English words cut to their stem, and pairs of the
/// other characters, because Japanese has no spaces. Hiragana is mostly grammar and is left out.
fn words(text: &str) -> HashSet<String> {
    let text = ComposingNormalizerBorrowed::new_nfkc().normalize(text);
    let chars: Vec<char> = without_labels(text.into_owned()).chars().collect();
    let mut found = HashSet::new();
    let mut at = 0usize;
    // Kanji and katakana are separate words, as in 「議事録テンプレート」.
    let katakana = |c: char| ('ァ'..='ー').contains(&c);
    for run in chars.chunk_by(|&a, &b| script(a) == script(b) && katakana(a) == katakana(b)) {
        let before = &chars[..at];
        at += run.len();
        let word = run.iter().collect::<String>().to_lowercase();
        match script(run[0]) {
            Script::Digit => {
                found.insert(word);
            }
            Script::Latin if ends_contraction(before, &word) => {}
            Script::Latin => {
                if is_name(before, run, &chars[at..]) || !STOP_WORDS.contains(&word.as_str()) {
                    found.insert(stem(&word));
                }
            }
            Script::Other if run.len() == 1 => {
                found.insert(word);
            }
            Script::Other => found.extend(run.windows(2).map(|pair| pair.iter().collect())),
            _ => {}
        }
    }
    found
}

/// The index of the line in `segments` that `item` comes from: the passage that shares the most of
/// its words, where rare words count more than common ones. `None` when no passage shares enough of
/// them, as for an item in the model's own words.
///
/// The minutes call the speakers by their `names`. Like the labels, these do not count when nobody
/// says them.
pub fn source_line(item: &str, segments: &[Segment], names: &[&str]) -> Option<usize> {
    let mut wanted = words(&split_details(item).0);
    let lines: Vec<HashSet<String>> = segments.iter().map(|seg| words(&seg.text)).collect();
    for word in names.iter().flat_map(|name| words(name)) {
        if !lines.iter().any(|line| line.contains(&word)) {
            wanted.remove(&word);
        }
    }
    // What the minutes call the user without a name.
    wanted.remove("自分");
    if wanted.is_empty() {
        return None;
    }
    let weights: HashMap<&str, f64> = wanted
        .iter()
        .map(|word| {
            let uses = lines.iter().filter(|line| line.contains(word)).count();
            let rarity = lines.len() as f64 / (uses as f64).max(0.5);
            (word.as_str(), (1.0 + rarity).ln())
        })
        .collect();
    let total: f64 = weights.values().sum();
    let shared = |lines: &[HashSet<String>]| -> f64 {
        let used = |word: &&str| lines.iter().any(|line| line.contains(*word));
        weights
            .keys()
            .filter(|w| used(w))
            .map(|w| weights[*w])
            .sum::<f64>()
            / total
    };
    // A long line has any word more easily.
    let average = lines.iter().map(HashSet::len).sum::<usize>() as f64 / lines.len().max(1) as f64;

    let mut best: Option<(f64, usize)> = None;
    for first in 0..lines.len() {
        for count in 1..=MAX_LINES.min(lines.len() - first) {
            let passage = &lines[first..first + count];
            let part = shared(passage);
            if part < MIN_SHARED {
                continue;
            }
            let length = passage.iter().map(HashSet::len).sum::<usize>() as f64;
            let length = (length / (MAX_LINES as f64 * average)).max(1.0);
            let score = part * 2.0 / (1.0 + length) * (1.0 - LINE_COST * (count - 1) as f64);
            if best.is_none_or(|(top, _)| score > top + 1e-9) {
                // The line of the passage with the most of it, the first of equal ones.
                let line = (first..first + count)
                    .rev()
                    .max_by(|&a, &b| shared(&lines[a..=a]).total_cmp(&shared(&lines[b..=b])))
                    .unwrap_or(first);
                best = Some((score, line));
            }
        }
    }
    best.map(|(_, line)| line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segments(lines: &[(u64, &str)]) -> Vec<Segment> {
        let lines = lines.iter().enumerate();
        lines
            .map(|(idx, (secs, text))| Segment {
                idx: idx as u32,
                start_ms: secs * 1000,
                end_ms: secs * 1000 + 1000,
                text: (*text).into(),
                speaker_id: None,
            })
            .collect()
    }

    #[test]
    fn words_carry_the_subject() {
        let found = |text| {
            let mut words: Vec<String> = words(text).into_iter().collect();
            words.sort();
            words
        };
        assert_eq!(
            found("２月２５日の会議室を予約します"),
            ["2", "25", "予約", "会議", "日", "月", "議室"]
        );
        assert_eq!(
            found("議事録テンプレ"),
            ["テン", "プレ", "ンプ", "事録", "議事"]
        );
        assert_eq!(found("We moved the articles"), ["articl", "mov"]);
        assert_eq!(found("Update the pages"), found("I updated a page"));
        assert_eq!(found("Don’t buy a speaker"), ["bui", "don", "speake"]);
        assert_eq!(
            found("Rename it to 'Checkout'"),
            found("checkout, renaming")
        );
        assert!(found("はい、そうですね。").is_empty());
    }

    #[test]
    fn forms_of_an_english_word_have_the_same_stem() {
        for forms in [
            ["page", "pages", "paged"],
            ["meeting", "meetings", "meet"],
            ["class", "classes", "classed"],
            ["plan", "plans", "planning"],
            ["agree", "agrees", "agreed"],
            ["copy", "copies", "copied"],
            ["focus", "focused", "focusing"],
            ["process", "processes", "processed"],
            ["use", "uses", "using"],
        ] {
            assert_eq!(stem(forms[0]), stem(forms[1]), "{forms:?}");
            assert_eq!(stem(forms[0]), stem(forms[2]), "{forms:?}");
        }
    }

    #[test]
    fn single_letters_are_names_and_speaker_labels_are_not() {
        let has = |text: &str, word: &str| words(text).contains(word);
        for text in [
            "A案",
            "「A」を採用",
            "案Aで進める",
            "プランAを採用",
            "Choose option \"A\"",
        ] {
            assert!(has(text, "a"), "{text}");
        }
        assert!(has("Ask IT about it", "it") && !has("Ask about it", "it"));
        for text in ["A plan for May", "We need a plan. A short one"] {
            assert!(!has(text, "a"), "{text}");
        }
        assert!(has("Choose option B", "b"));
        for text in [
            "話者1とSpeaker 12",
            "話者1、2と3",
            "Speakers 1, 2, and 3",
            "Speaker 4 and 1",
            "相手2と同席者3",
            "Guest 2 and In-room 3",
            "self",
        ] {
            assert!(words(text).is_empty(), "{text}: {:?}", words(text));
        }
        assert!(has("取引相手2社に送る", "2"));
        assert!(has("Speaker 1 buys 3 speakers", "3"));
        assert!(has("話者1、3日までに送る", "3"));
    }

    #[test]
    fn finds_the_line_by_its_words() {
        let ja = segments(&[
            (0, "それでは始めます。会場の話からです。"),
            (8, "前回は窮屈だったので、今回は1階のホールにしたいです。"),
            (20, "いいですね。じゃあ予約は私が今日中に取っておきます。"),
            (31, "申し込みはフォームでお願いします。"),
            (40, "はい、わかりました。"),
        ]);
        let line = |item| source_line(item, &ja, &[]);
        assert_eq!(line("会場：１階のホール"), Some(1));
        assert_eq!(line("予約を今日中に取る"), Some(2));
        assert_eq!(
            line("申し込みフォームを作成する（担当: 話者3、期限: 今日中）"),
            Some(3)
        );
        // In the model's own words, or without any.
        assert_eq!(line("全員の合意を得た"), None);
        assert_eq!(line("よろしく"), None);
        assert_eq!(source_line("予約", &[], &[]), None);

        let en = segments(&[
            (0, "About ninety articles haven't been opened in a year."),
            (9, "Drop them. And who sets up the redirects?"),
            (15, "I will, by Friday."),
        ]);
        assert_eq!(source_line("Set up redirects", &en, &[]), Some(1));

        // Four of the five words are a name that the line does not have.
        let item = "Juan Carlos Garcia Lopez sets redirects";
        let wordy = segments(&[(0, "Hello."), (9, "The redirects first.")]);
        assert_eq!(source_line(item, &wordy, &[]), None);
        let names = ["Juan Carlos Garcia Lopez"];
        assert_eq!(source_line(item, &wordy, &names), Some(1));
    }

    #[test]
    fn a_long_line_does_not_win_by_its_length() {
        let long = "First the agenda, the budget, the launch, the hiring plan, the volume, the \
                    office, the holidays, the survey, the logo, the channel and the parking.";
        let mut said = vec![(0, long)];
        said.extend((1..12).map(|n| (n * 10, "Good.")));
        said.push((200, "Volume and channel go on a touch pad."));
        let lines = segments(&said);
        assert_eq!(source_line("Volume, channel", &lines, &[]), Some(12));
    }
}
