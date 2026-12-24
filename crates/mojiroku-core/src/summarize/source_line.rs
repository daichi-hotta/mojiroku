//! The transcript line that a decision or a to-do comes from (Issue #38). Saved minutes have no
//! times for them, so the line is found by the words they share (ADR-0076).
use super::minutes::split_details;
use crate::Segment;
use icu_normalizer::ComposingNormalizerBorrowed;
use std::collections::{HashMap, HashSet};

/// One turn often spreads over several lines.
const MAX_LINES: usize = 3;
/// What each line after the first costs, so that the shorter of two equal passages wins.
const LINE_COST: f64 = 0.06;
/// Below this share of the item's words, no line is better than a wrong one.
const MIN_SHARED: f64 = 0.2;

/// English words that say nothing about the subject.
const STOP_WORDS: [&str; 36] = [
    "the", "a", "an", "of", "to", "and", "or", "in", "on", "for", "is", "are", "be", "was", "with",
    "as", "at", "by", "it", "that", "this", "will", "we", "i", "you", "do", "not", "no", "from",
    "into", "their", "its", "if", "so", "than", "then",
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

/// The text without `Speaker 3` and 「話者3」: the model reads these labels, but nobody says them.
fn without_labels(mut text: String) -> String {
    for label in ["speaker", "話者"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(label).map(|at| from + at) {
            let rest = text[at + label.len()..].trim_start();
            let number = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            from = at;
            if number.len() < rest.len() {
                text.replace_range(at..text.len() - number.len(), " ");
            } else {
                from += label.len();
            }
        }
    }
    text
}

/// The stem of an English word: `page` and `pages`, or `update` and `updating`, have the same one.
fn stem(word: &str) -> String {
    let cut = |word: &str, end: &str| {
        let stem = word.strip_suffix(end)?;
        (stem.chars().count() >= 3).then(|| stem.to_string())
    };
    let mut endings = ["ing", "ed", "es", "s"].iter();
    let stem = endings
        .find_map(|end| cut(word, end))
        .unwrap_or(word.into());
    let stem = cut(&stem, "e").unwrap_or(stem);
    stem.chars().take(6).collect()
}

/// The words that carry the subject: numbers, English words cut to their stem, and pairs of the
/// other characters, because Japanese has no spaces. Hiragana is mostly grammar and is left out.
fn words(text: &str) -> HashSet<String> {
    let text = ComposingNormalizerBorrowed::new_nfkc()
        .normalize(text)
        .to_lowercase();
    let chars: Vec<char> = without_labels(text).chars().collect();
    let mut found = HashSet::new();
    let mut at = 0usize;
    // Kanji and katakana are separate words, as in 「議事録テンプレート」.
    let katakana = |c: char| ('ァ'..='ー').contains(&c);
    for run in chars.chunk_by(|&a, &b| script(a) == script(b) && katakana(a) == katakana(b)) {
        let before = at.checked_sub(1).map(|i| chars[i]);
        at += run.len();
        let word: String = run.iter().collect();
        match script(run[0]) {
            Script::Digit => {
                found.insert(word);
            }
            // The end of `don't` is no word.
            Script::Latin if matches!(before, Some('\'' | '’')) => {}
            Script::Latin => {
                // 「A案」 has a name in it, "a plan" has not.
                let named =
                    run.len() == 1 && chars.get(at).is_some_and(|&c| script(c) == Script::Other);
                if named || !STOP_WORDS.contains(&word.as_str()) {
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
pub fn source_line(item: &str, segments: &[Segment]) -> Option<usize> {
    let wanted = words(&split_details(item).0);
    if wanted.is_empty() {
        return None;
    }
    let lines: Vec<HashSet<String>> = segments.iter().map(|seg| words(&seg.text)).collect();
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
        assert_eq!(found("話者1とSpeaker 12がA案とB案"), ["a", "b", "案"]);
        assert_eq!(found("Don’t buy a speaker"), ["buy", "don", "speake"]);
        assert!(found("はい、そうですね。").is_empty());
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
        let line = |item| source_line(item, &ja);
        assert_eq!(line("会場：１階のホール"), Some(1));
        assert_eq!(line("予約を今日中に取る"), Some(2));
        assert_eq!(
            line("申し込みフォームを作成する（担当: 話者3、期限: 今日中）"),
            Some(3)
        );
        // In the model's own words, or without any.
        assert_eq!(line("全員の合意を得た"), None);
        assert_eq!(line("よろしく"), None);
        assert_eq!(source_line("予約", &[]), None);

        let en = segments(&[
            (0, "About ninety articles haven't been opened in a year."),
            (9, "Drop them. And who sets up the redirects?"),
            (15, "I will, by Friday."),
        ]);
        assert_eq!(source_line("Set up redirects", &en), Some(1));
    }

    #[test]
    fn a_long_line_does_not_win_by_its_length() {
        let long = "First the agenda, the budget, the launch, the hiring plan, the volume, the \
                    office, the holidays, the survey, the logo, the channel and the parking.";
        let mut said = vec![(0, long)];
        said.extend((1..12).map(|n| (n * 10, "Good.")));
        said.push((200, "Volume and channel go on a touch pad."));
        let lines = segments(&said);
        assert_eq!(source_line("Volume, channel", &lines), Some(12));
    }
}
