//! Give the final transcript back the words that only the live captions have (Issue #474, ADR-0077).
//!
//! Whisper hears a meeting twice: in short windows for the captions and in windows of 30 s for the
//! final transcript. The long windows skip words now and then. Where the two texts agree on both
//! sides of a place and the final text has nothing there, the live words are put in. Everything
//! else stays as the final transcript has it.

use crate::schemas::{Segment, Transcript};
use crate::store::SavedLiveCaption;

/// What Whisper writes where nobody says a word (ADR-0031), as the tokens of [`Unit`] in one word.
const INVENTED: [&str; 9] = [
    "ご視聴",
    "ありがとうございました",
    "チャンネル登録",
    "おやすみなさい",
    "おわり",
    "thankyou",
    "thanks",
    "forwatching",
    "ん",
];
/// How far the times of the same word may be apart in the two transcripts.
const SAME_TIME_MS: u64 = 30_000;
/// Nobody speaks slower: a third of a second for a kana, half a second for a short English word.
const SLOWEST_MS_PER_BYTE: u64 = 100;
/// An agreement must have at least this weight, see [`Unit::weight`]. One letter agrees by chance.
const SOLID: usize = 2;
/// Words of this weight get a line of their own between two lines. Shorter ones join one of them, unless
/// they were said in a pause.
const OWN_LINE: usize = 6;
/// Words of this weight that the final transcript has within [`SAME_TIME_MS`] are the same words.
const LONG: usize = 12;

/// A letter of a script without spaces, or a word.
struct Unit {
    token: String,
    /// Index of the segment or caption, and the bytes in its text.
    part: usize,
    start: usize,
    end: usize,
    from_ms: u64,
    to_ms: u64,
}

impl Unit {
    fn weight(&self) -> usize {
        if self.token.chars().all(is_letter_word) {
            1
        } else {
            2
        }
    }
}

/// Kana and Chinese characters: one letter is a unit, because there are no spaces.
fn is_letter_word(c: char) -> bool {
    matches!(c, '\u{3005}'..='\u{3007}' | '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

fn units<'a>(parts: impl Iterator<Item = (&'a str, u64, u64)>) -> Vec<Unit> {
    let normalizer = icu_normalizer::ComposingNormalizerBorrowed::new_nfkc();
    let mut out = Vec::new();
    for (part, (text, from_ms, to_ms)) in parts.enumerate() {
        let mut word: Option<(usize, usize)> = None;
        let mut spans = Vec::new();
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            if matches!(c, 'ー' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ') {
                // How long a vowel is held is written differently each time.
                spans.extend(word.take());
            } else if is_letter_word(c) {
                spans.extend(word.take());
                spans.push((at, end));
            } else if c.is_alphanumeric() || (matches!(c, '\'' | '’') && word.is_some()) {
                word = Some((word.map_or(at, |w| w.0), end));
            } else {
                spans.extend(word.take());
            }
        }
        spans.extend(word);
        // A line often lasts until the next one begins, long after its last word.
        let length = to_ms
            .saturating_sub(from_ms)
            .min(text.len() as u64 * SLOWEST_MS_PER_BYTE);
        let time = |byte: usize| from_ms + length * byte as u64 / text.len().max(1) as u64;
        out.extend(spans.into_iter().map(|(start, end)| {
            Unit {
                token: normalizer
                    .normalize(&text[start..end])
                    .to_lowercase()
                    .replace(['\'', '’'], ""),
                part,
                start,
                end,
                from_ms: time(start),
                to_ms: time(end),
            }
        }));
    }
    out
}

/// The pairs of equal units, in order, that agree in the longest runs. Compares only what was
/// said at about the same time, so an hour of speech takes well under a second.
fn align(ours: &[Unit], theirs: &[Unit]) -> Vec<(usize, usize)> {
    const ABOVE: u8 = 0;
    const LEFT: u8 = 1;
    const MATCH: u8 = 2;
    const LONGER_RUN: u8 = 4;
    // One row for each of `theirs`. Column i stands for "the first i of ours are used".
    let mut rows: Vec<(usize, Vec<u8>)> = Vec::with_capacity(theirs.len());
    let (mut low, mut high) = (0, 0);
    // Best score so far, and best score when the last units matched.
    let mut best = vec![0i32];
    let mut matched = vec![i32::MIN / 2];
    for their in theirs {
        let (last_low, last_high) = (low, high);
        while low < ours.len() && ours[low].from_ms + SAME_TIME_MS < their.from_ms {
            low += 1;
        }
        high = high.max(low);
        while high < ours.len() && ours[high].from_ms <= their.from_ms + SAME_TIME_MS {
            high += 1;
        }
        let at = |row: &[i32], i: usize, missing: Option<i32>| match missing {
            Some(value) if i < last_low || i > last_high => value,
            _ => row[i.clamp(last_low, last_high) - last_low],
        };
        let width = high - low + 1;
        let (mut new_best, mut new_matched) =
            (Vec::with_capacity(width), Vec::with_capacity(width));
        let mut steps = Vec::with_capacity(width);
        for i in low..=high {
            let mut score = at(&best, i, None);
            let mut step = ABOVE;
            let mut run = i32::MIN / 2;
            if i > low {
                if new_best[i - low - 1] > score {
                    score = new_best[i - low - 1];
                    step = LEFT;
                }
                if ours[i - 1].token == their.token {
                    let new_run = at(&best, i - 1, None) + 1;
                    let longer = at(&matched, i - 1, Some(i32::MIN / 2)) + 2;
                    run = new_run.max(longer);
                    if run >= score {
                        score = run;
                        step = MATCH;
                    }
                    if longer >= new_run {
                        step |= LONGER_RUN;
                    }
                }
            }
            new_best.push(score);
            new_matched.push(run);
            steps.push(step);
        }
        rows.push((low, steps));
        (best, matched) = (new_best, new_matched);
    }
    let mut pairs = Vec::new();
    let mut i = high;
    let mut in_run = false;
    for (j, (low, steps)) in rows.iter().enumerate().rev() {
        i = i.min(low + steps.len() - 1);
        loop {
            let step = steps[i - low];
            if in_run || step & 3 == MATCH {
                i -= 1;
                pairs.push((i, j));
                in_run = step & LONGER_RUN != 0;
            } else if step & 3 == LEFT {
                i -= 1;
                continue;
            }
            break;
        }
    }
    pairs.reverse();
    pairs
}

/// Where the final transcript has nothing between two places on which both agree:
/// `(index into ours, first of theirs, end of theirs)`.
fn missing(ours: &[Unit], theirs: &[Unit]) -> Vec<(usize, usize, usize)> {
    let pairs = align(ours, theirs);
    let mut out = Vec::new();
    // End of the last agreement on both sides.
    let (mut a, mut c) = (0, 0);
    let mut k = 0;
    while k < pairs.len() {
        let first = k;
        k += 1;
        while k < pairs.len() && pairs[k] == (pairs[k - 1].0 + 1, pairs[k - 1].1 + 1) {
            k += 1;
        }
        let weight: usize = pairs[first..k].iter().map(|p| ours[p.0].weight()).sum();
        if weight < SOLID {
            continue;
        }
        let (b, d) = pairs[first];
        if a == b && c < d {
            out.push((a, c, d));
        }
        (a, c) = (pairs[k - 1].0 + 1, pairs[k - 1].1 + 1);
    }
    if a == ours.len() && c < theirs.len() {
        out.push((a, c, theirs.len()));
    }
    out
}

/// Whether `new` was said while the final transcript has no word.
fn in_a_pause(ours: &[Unit], at: usize, new: &[Unit]) -> bool {
    let before = at.checked_sub(1).map(|i| &ours[i]);
    before.is_none_or(|u| u.to_ms <= new[0].from_ms)
        && ours
            .get(at)
            .is_none_or(|u| u.from_ms >= new[new.len() - 1].to_ms)
}

/// Put the words that only `captions` have into `transcript`. Both are one track, with the times
/// of that track. Captions without a time are left out.
pub fn add_missing_words(transcript: &mut Transcript, captions: &[SavedLiveCaption]) {
    let live = Live::new(captions);
    let segments = &mut transcript.segments;
    let ours = units(
        segments
            .iter()
            .map(|s| (s.text.as_str(), s.start_ms, s.end_ms)),
    );
    // From the end, so that the places before stay where they are.
    for (at, from, to) in missing(&ours, &live.units).into_iter().rev() {
        if !is_there_already(&ours, at, &live.units[from..to]) {
            insert(segments, &ours, at, &live.words(&ours, at, from, to));
        }
    }
}

/// Short words come back all the time, so only a repetition right here counts for them.
fn is_there_already(ours: &[Unit], at: usize, new: &[Unit]) -> bool {
    let nearby = if new.iter().map(Unit::weight).sum::<usize>() < LONG {
        at.saturating_sub(new.len())..ours.len().min(at + new.len())
    } else {
        0..ours.len()
    };
    ours[nearby].windows(new.len()).any(|part| {
        part[0].from_ms.abs_diff(new[0].from_ms) <= SAME_TIME_MS
            && part.iter().zip(new).all(|(a, b)| a.token == b.token)
    })
}

/// The captions of one track in the order in which they were said.
struct Live<'a> {
    captions: Vec<(&'a str, u64, u64)>,
    units: Vec<Unit>,
}

/// Words that only the captions have.
struct Words<'a> {
    /// Text with its punctuation, start and end, one for each caption.
    pieces: Vec<(&'a str, u64, u64)>,
    /// Whether they are lines of their own if they stand between two lines.
    lines: bool,
    /// Whether the captions pause before and after them.
    pause_before: bool,
    pause_after: bool,
}

impl<'a> Live<'a> {
    fn new(captions: &'a [SavedLiveCaption]) -> Self {
        let mut captions: Vec<_> = captions
            .iter()
            .filter_map(|c| Some((c.text.as_str(), c.start_ms?, c.end_ms?)))
            .collect();
        captions.sort_by_key(|c| c.1);
        let units = units(captions.iter().copied());
        Self { captions, units }
    }

    fn words(&self, ours: &[Unit], at: usize, from: usize, to: usize) -> Words<'a> {
        let new = &self.units[from..to];
        let mut next = from;
        let pieces = new
            .chunk_by(|a, b| a.part == b.part)
            .filter_map(|piece| {
                next += piece.len();
                let (first, last) = (&piece[0], &piece[piece.len() - 1]);
                let caption = self.captions[first.part].0;
                // Up to the next word, or to the end of the caption.
                let (end, end_ms) = match self.units.get(next) {
                    Some(unit) if unit.part == first.part => (unit.start, last.to_ms),
                    _ => (caption.len(), self.captions[first.part].2),
                };
                let mut said: String = piece.iter().map(|u| u.token.as_str()).collect();
                for phrase in INVENTED {
                    said = said.replace(phrase, "");
                }
                (!said.is_empty())
                    .then(|| (caption[first.start..end].trim_end(), first.from_ms, end_ms))
            })
            .collect();
        Words {
            pieces,
            lines: new.iter().map(Unit::weight).sum::<usize>() >= OWN_LINE
                || in_a_pause(ours, at, new),
            pause_before: self.pause(from),
            pause_after: self.pause(to),
        }
    }

    /// Is there a pause in front of this unit? A Japanese caption has a space there.
    fn pause(&self, at: usize) -> bool {
        let (Some(before), Some(after)) = (at.checked_sub(1), self.units.get(at)) else {
            return true;
        };
        let before = &self.units[before];
        before.part != after.part || {
            let between = &self.captions[after.part].0[before.end..after.start];
            between.contains(is_punctuation)
                || before.weight() == 1 && between.contains(char::is_whitespace)
        }
    }
}

fn is_punctuation(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace()
}

/// Captions in one line of text, with a comma where a Japanese one has a space.
fn one_line<'a>(captions: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for word in captions.flat_map(str::split_whitespace) {
        if let (Some(last), Some(first)) = (out.chars().last(), word.chars().next()) {
            if is_letter_word(last) && is_letter_word(first) {
                out.push('、');
            } else if last.is_ascii() && first.is_ascii() {
                out.push(' ');
            }
        }
        out.push_str(word);
    }
    out
}

/// Put `new` in front of `ours[at]`: into the text of the line there, or as lines of its own when
/// it is long enough and stands between two lines.
fn insert(segments: &mut Vec<Segment>, ours: &[Unit], at: usize, new: &Words) {
    if new.pieces.is_empty() {
        return;
    }
    let before = at.checked_sub(1).map(|i| &ours[i]);
    let after = ours.get(at);
    let same_line = matches!((before, after), (Some(b), Some(a)) if a.part == b.part);
    if !same_line && new.lines && new.pause_before && new.pause_after || ours.is_empty() {
        let index = after.map_or(segments.len(), |u| u.part);
        // The times of the two transcripts differ a little, but the lines stay in order.
        let mut earliest = index.checked_sub(1).map_or(0, |i| segments[i].start_ms);
        let latest = segments.get(index).map_or(u64::MAX, |s| s.start_ms);
        let lines = new.pieces.iter().map(|&(text, start_ms, end_ms)| {
            let start_ms = start_ms.min(latest).max(earliest);
            earliest = start_ms;
            Segment {
                idx: 0,
                start_ms,
                end_ms: end_ms.max(start_ms),
                text: one_line(std::iter::once(text)),
                speaker_id: None,
            }
        });
        segments.splice(index..index, lines);
        return;
    }
    let text = one_line(new.pieces.iter().map(|p| p.0));
    let bare = text.trim_end_matches(is_punctuation);
    let has_spaces = !bare.ends_with(is_letter_word);
    // The words end what was said before, or they begin what comes next.
    let ends = match (before, after) {
        (Some(_), None) => true,
        (Some(b), Some(a)) => {
            let line = &segments[b.part].text;
            let rest = &line[b.end..if same_line { a.start } else { line.len() }];
            !new.pause_before
                && if new.pause_after {
                    !same_line || rest.contains(is_punctuation)
                } else {
                    !same_line && !rest.contains(is_punctuation)
                }
        }
        (None, _) => false,
    };
    if let (true, Some(b)) = (ends, before) {
        let space = if has_spaces { " " } else { "" };
        segments[b.part]
            .text
            .insert_str(b.end, &format!("{space}{bare}"));
    } else if let Some(a) = after {
        let gap = if has_spaces {
            " "
        } else if new.pause_after && bare.len() == text.len() {
            "、"
        } else {
            ""
        };
        segments[a.part]
            .text
            .insert_str(a.start, &format!("{text}{gap}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caption(start_ms: u64, end_ms: u64, text: &str) -> SavedLiveCaption {
        SavedLiveCaption {
            caption_id: start_ms as i64,
            text: text.into(),
            committed: true,
            track: None,
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
        }
    }

    /// The lines of the final transcript after the captions were added.
    fn combined(lines: &[(u64, u64, &str)], captions: &[(u64, u64, &str)]) -> Vec<Segment> {
        let segments = lines.iter().map(|&(start_ms, end_ms, text)| Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: text.into(),
            speaker_id: None,
        });
        let mut transcript = Transcript {
            language: None,
            segments: segments.collect(),
        };
        let captions: Vec<_> = captions.iter().map(|c| caption(c.0, c.1, c.2)).collect();
        add_missing_words(&mut transcript, &captions);
        transcript.segments
    }

    fn texts(segments: &[Segment]) -> Vec<&str> {
        segments.iter().map(|s| s.text.as_str()).collect()
    }

    /// One line of each, said at the same time.
    fn line(final_text: &str, live: &str) -> String {
        texts(&combined(&[(0, 3_000, final_text)], &[(0, 3_000, live)])).join("|")
    }

    #[test]
    fn words_that_only_the_captions_have_are_put_in() {
        assert_eq!(
            line("うちは、徒歩圏なのよ。", "うちは結果が徒歩圏なのよ"),
            "うちは、結果が徒歩圏なのよ。"
        );
        assert_eq!(
            line(
                "And then the rest is obvious.",
                "and then the rest is obvious, isn't it?"
            ),
            "And then the rest is obvious isn't it."
        );
        assert_eq!(
            line(
                "Right click for these",
                "Right click for these various things to--"
            ),
            "Right click for these various things to"
        );
    }

    #[test]
    fn a_pause_in_the_captions_decides_to_which_sentence_words_belong() {
        assert_eq!(
            line(
                "行きました。昨日は休みです。",
                "行きましたよね 昨日は休みです"
            ),
            "行きましたよね。昨日は休みです。"
        );
        assert_eq!(
            line(
                "行きました。昨日は休みです。",
                "行きました でも昨日は休みです"
            ),
            "行きました。でも昨日は休みです。"
        );
        assert_eq!(
            line(
                "行きました。昨日は休みです。",
                "行きました それで 昨日は休みです"
            ),
            "行きました。それで、昨日は休みです。"
        );
        let two = [
            (0, 4_000, "行きました。"),
            (4_000, 9_000, "昨日は休みです。"),
        ];
        let live = |text| combined(&two, &[(0, 9_000, text)]);
        assert_eq!(
            texts(&live("行きましたよね 昨日は休みです")),
            ["行きましたよね。", "昨日は休みです。"]
        );
        assert_eq!(
            texts(&live("行きました でも昨日は休みです")),
            ["行きました。", "でも昨日は休みです。"]
        );
    }

    #[test]
    fn everything_else_stays_as_it_is() {
        for (final_text, live) in [
            // Other words, fewer words, other punctuation, a longer vowel.
            ("庭の工事をしました。", "光の工事をしました"),
            ("なんか庭の工事をしました。", "工事をしました"),
            ("そうだね、いいね。", "そうだねー いいねぇ。"),
            ("It is easy to find.", "it's easy to find"),
            // One letter is the same by chance.
            ("雨が降る", "風邪が治る"),
            // Said twice in the captions.
            ("この前まで休みだった", "この前この前まで休みだった"),
            ("I could not find it.", "I could not find it. find it."),
        ] {
            assert_eq!(line(final_text, live), final_text);
        }
        assert_eq!(line("今日は晴れです。", ""), "今日は晴れです。");
    }

    #[test]
    fn a_lost_sentence_gets_a_line_of_its_own_with_its_time() {
        let lines = [
            (0, 5_000, "人間関係の話です。"),
            (20_000, 25_000, "最近このお盆に会いました。"),
        ];
        let captions = [
            (0, 5_000, "人間関係の話です"),
            (8_000, 10_000, "おお そうなの？"),
            (12_000, 13_000, "うんうん。"),
            (20_000, 25_000, "最近このお盆に会いました"),
        ];
        // Even one word is a line of its own in a pause.
        let reply = [captions[0], (8_000, 9_000, "うん。"), captions[3]];
        assert_eq!(texts(&combined(&lines, &reply))[1], "うん。");
        let out = combined(&lines, &captions);
        assert_eq!(
            texts(&out),
            [
                "人間関係の話です。",
                "おお、そうなの？",
                "うんうん。",
                "最近このお盆に会いました。"
            ]
        );
        assert_eq!((out[1].start_ms, out[1].end_ms), (8_000, 10_000));
        assert_eq!((out[2].start_ms, out[2].end_ms), (12_000, 13_000));
        // The lines stay in order when the times of the two transcripts do not fit.
        let early = [
            (0, 21_000, "人間関係の話です。"),
            (21_000, 25_000, lines[1].2),
        ];
        let late = captions.map(|(start, end, text)| (start + 15_000, end + 15_000, text));
        let out = combined(&early, &late);
        assert_eq!(out.len(), 4);
        assert!(out.windows(2).all(|two| two[0].start_ms <= two[1].start_ms));
        // Without any final line there is nothing to compare with.
        assert_eq!(
            texts(&combined(&[], &captions[1..3])),
            ["おお、そうなの？", "うんうん。"]
        );
    }

    #[test]
    fn what_whisper_invents_in_silence_is_not_added() {
        let lines = [(0, 5_000, "今日はここまでです。")];
        let captions = [
            (0, 5_000, "今日はここまでです"),
            (9_000, 12_000, "ご視聴ありがとうございました"),
            (20_000, 22_000, "Thank you."),
            (24_000, 26_000, "おわり。おわり。"),
            (28_000, 29_000, "んー、ん。"),
        ];
        assert_eq!(
            texts(&combined(&lines, &captions)),
            ["今日はここまでです。"]
        );
    }

    #[test]
    fn captions_without_a_time_are_left_out() {
        let mut old = caption(0, 1, "今日は本当に晴れです");
        old.start_ms = None;
        let mut transcript = Transcript {
            language: None,
            segments: combined(&[(0, 5_000, "今日は晴れです。")], &[]),
        };
        add_missing_words(&mut transcript, &[old]);
        assert_eq!(texts(&transcript.segments), ["今日は晴れです。"]);
    }

    #[test]
    fn words_that_were_said_again_much_later_are_not_the_same() {
        let lines = [
            (0, 5_000, "予定の話です。"),
            (600_000, 605_000, "次の話をしましょう。"),
        ];
        let captions = [
            (0, 5_000, "予定の話です"),
            (100_000, 105_000, "次の話をしましょう。"),
            (600_000, 605_000, "次の話をしましょう"),
        ];
        let out = combined(&lines, &captions);
        let again = "次の話をしましょう。";
        assert_eq!(texts(&out), ["予定の話です。", again, again]);
        assert_eq!(out[1].start_ms, 100_000);
    }

    #[test]
    fn a_long_meeting_takes_little_time() {
        // An hour. The words come back after a while, but never at the same time.
        let words = [
            "売上", "予定", "会議", "資料", "確認", "来週", "担当", "連絡", "変更", "決定",
        ];
        let text = |n: usize| -> String {
            let word = |k: usize| words[(n * 7 + k * k + n / 10) % words.len()];
            (0..12).map(word).collect::<Vec<_>>().join("と")
        };
        let lines: Vec<(u64, u64, String)> = (0..720)
            .map(|n| (n as u64 * 5_000, n as u64 * 5_000 + 5_000, text(n)))
            .collect();
        let borrowed: Vec<_> = lines.iter().map(|l| (l.0, l.1, l.2.as_str())).collect();
        let started = std::time::Instant::now();
        let out = combined(&borrowed, &borrowed);
        assert_eq!(
            texts(&out),
            borrowed.iter().map(|l| l.2).collect::<Vec<_>>()
        );
        assert!(started.elapsed().as_secs() < 10);
    }
}
