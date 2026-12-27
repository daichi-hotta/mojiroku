//! Give the final transcript back the words that only the live captions have (Issue #474, ADR-0077).
//!
//! Whisper hears a meeting twice: in short windows for the captions and in windows of 30 s for the
//! final transcript. The long windows skip words now and then. Where the two texts agree on both
//! sides of a place and the final text has nothing there, the live words are put in. Everything
//! else stays as the final transcript has it.

use crate::schemas::{Segment, Transcript};
use crate::store::SavedLiveCaption;

/// What Whisper writes where nobody says a word (ADR-0031), as the tokens of [`Unit`] in one word.
/// People say these too, so a text is only left out when it holds nothing else.
const INVENTED: [&str; 7] = [
    "ありがとうございました",
    "おやすみなさい",
    "おわり",
    "最後まで",
    "thankyou",
    "thanks",
    "ん",
];
/// Nobody says these in a meeting, so the words around them are made up too.
const ALWAYS_INVENTED: [&str; 3] = ["ご視聴", "チャンネル登録", "forwatching"];
/// Number words, as tokens. A Japanese number is one letter each.
const JAPANESE_NUMBERS: &str = "〇一二三四五六七八九十百千万億兆半";
const ENGLISH_NUMBERS: &str =
    "zero one two three four five six seven eight nine ten eleven twelve \
    thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty \
    seventy eighty ninety hundred hundreds thousand thousands million millions billion billions \
    trillion dozen half quarter";
/// Right in front of a number they make another one of it.
const BEFORE_A_NUMBER: [&str; 6] = ["数", "何", "マイナス", "minus", "negative", "point"];
/// Words with a number in them that count nothing.
const NO_NUMBER: [&str; 15] = [
    "一緒", "一度", "一番", "一般", "一部", "一応", "一旦", "一切", "一定", "一体", "一致", "一気",
    "一方", "一言", "十分",
];
/// Numbers with fewer words between them can be one amount: 「3時半」, "10 to 15", "one hundred and fifty".
const ONE_AMOUNT: usize = 5;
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
    number: bool,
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

/// `rest` is the text from this token on.
fn is_number(token: &str, rest: &str) -> bool {
    token
        .trim_start_matches(is_sign_before)
        .starts_with(|c: char| c.is_ascii_digit())
        || token.chars().all(|c| JAPANESE_NUMBERS.contains(c))
            && !NO_NUMBER.iter().any(|word| rest.starts_with(word))
        || ENGLISH_NUMBERS.split(' ').any(|number| number == token)
}

/// Kana and Chinese characters: one letter is a unit, because there are no spaces.
fn is_letter_word(c: char) -> bool {
    matches!(c, '\u{3005}'..='\u{3007}' | '\u{3041}'..='\u{30fa}' | '\u{30fc}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

/// How long a vowel is held is written differently each time.
fn is_long_vowel(c: char) -> bool {
    matches!(c, 'ー' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ')
}

fn is_sign_before(c: char) -> bool {
    matches!(
        c,
        '-' | '−' | '－' | '+' | '＋' | '±' | '$' | '＄' | '¥' | '￥' | '€' | '£'
    )
}

fn is_sign_after(c: char) -> bool {
    matches!(c, '%' | '％' | '‰' | '°' | '℃' | '℉' | '€' | '£' | '$')
}

/// 10.5, 1,000, 10:30, 12/25 and 10-15 are one number each.
fn is_inside_a_number(c: char) -> bool {
    matches!(
        c,
        '.' | ',' | ':' | '/' | '-' | '~' | '．' | '，' | '：' | '／' | '－' | '–' | '〜' | '～'
    )
}

fn units<'a>(parts: impl Iterator<Item = (&'a str, u64, u64)>) -> Vec<Unit> {
    let normalizer = icu_normalizer::ComposingNormalizerBorrowed::new_nfkc();
    let mut out = Vec::new();
    for (part, (text, from_ms, to_ms)) in parts.enumerate() {
        let mut word: Option<(usize, usize)> = None;
        let mut spans = Vec::new();
        let mut last = ' ';
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            let next = text[end..].chars().next();
            let then_a_digit = next.is_some_and(char::is_numeric);
            // The sign of a number is a part of it: -$20 is not 20.
            let in_a_number = if word.is_some() {
                last.is_numeric() && (is_sign_after(c) || is_inside_a_number(c) && then_a_digit)
                    || is_sign_before(last) && is_sign_before(c)
            } else {
                let number = text[at..].trim_start_matches(is_sign_before);
                // Two of the same are a dash.
                is_sign_before(c)
                    && number.starts_with(char::is_numeric)
                    && ![Some(last), next].contains(&Some(c))
            };
            last = c;
            if is_long_vowel(c) {
                spans.extend(word.take());
                // Part of the letter before, so that nothing is put between them.
                if let Some(letter) = spans.last_mut().filter(|span| span.1 == at) {
                    letter.1 = end;
                }
            } else if is_letter_word(c) {
                spans.extend(word.take());
                spans.push((at, end));
            } else if c.is_alphanumeric()
                || in_a_number
                || (matches!(c, '\'' | '’') && word.is_some())
            {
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
            let token = normalizer
                .normalize(&text[start..end])
                .to_lowercase()
                .replace(|c| matches!(c, '\'' | '’' | ',') || is_long_vowel(c), "");
            Unit {
                number: is_number(&token, &text[start..]),
                token,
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

/// Whether `new` would change a number: 「十万円」 is not 「五十万円」 without a word. Both transcripts have
/// a number there, and the one of the final transcript stays. `apart` is true when the final transcript
/// ends a sentence there or `new` gets lines of its own.
fn changes_a_number(ours: &[Unit], at: usize, new: &[Unit], words: &Words, apart: bool) -> bool {
    let (before, after) = ours.split_at(at);
    let close = |left: Option<usize>, right: Option<usize>| {
        left.zip(right).is_some_and(|(l, r)| l + r < ONE_AMOUNT)
    };
    let from_start = |units: &[Unit]| units.iter().take(ONE_AMOUNT).position(|u| u.number);
    let from_end = |units: &[Unit]| units.iter().rev().take(ONE_AMOUNT).position(|u| u.number);
    let all: String = new.iter().map(|u| u.token.as_str()).collect();
    let left = close(from_end(before), from_start(new));
    let right = close(from_end(new), from_start(after))
        || from_start(after) == Some(0) && BEFORE_A_NUMBER.iter().any(|w| all.ends_with(w));
    // 「数」 behind the 10 of 「10人」, 「間」 behind 「10時」, 「から」 inside 「3時30分」.
    let short = new.len() < ONE_AMOUNT;
    let behind = short && from_end(before).is_some_and(|n| n <= 1);
    let inside = short && close(from_end(before), from_start(after));
    left && !(words.stop_before && apart)
        || right && !(words.stop_after && apart)
        || behind && !words.stop_before
        || inside && !apart
}

/// Whether `new` is in another script than the final transcript. The captions of a meeting in English are
/// in Japanese when the language was set wrong, and the final transcript was made again. A transcript
/// in both languages takes both.
fn is_another_language(ours: &[Unit], new: &[Unit], language: Option<&str>) -> bool {
    // A few words of the other language are normal.
    const FEW: usize = 3;
    let letters = |units: &[Unit]| units.iter().filter(|u| u.weight() == 1).count();
    let (japanese, all) = (letters(ours), ours.len());
    if japanese * 3 < all {
        // "OK" alone is said in Japanese too.
        let can_be_japanese = matches!(language, None | Some("ja" | "zh" | "yue"));
        let sure = all >= OWN_LINE || !can_be_japanese;
        sure && letters(new) > if japanese == 0 { 0 } else { FEW }
    } else {
        (all - japanese) * 10 < all && letters(new) == 0 && new.len() > FEW
    }
}

/// Put the words that only `captions` have into `transcript`. Both are one track, with the times
/// of that track. Captions without a time are left out. A transcript without a word stays empty: then
/// the voice detection found nobody in the whole track (ADR-0031).
pub fn add_missing_words(transcript: &mut Transcript, captions: &[SavedLiveCaption]) {
    let live = Live::new(captions);
    let language = transcript.language.as_deref();
    let segments = &mut transcript.segments;
    let ours = units(
        segments
            .iter()
            .map(|s| (s.text.as_str(), s.start_ms, s.end_ms)),
    );
    if ours.is_empty() {
        return;
    }
    // From the end, so that the places before stay where they are.
    for (at, from, to) in missing(&ours, &live.units).into_iter().rev() {
        let new = &live.units[from..to];
        let words = live.words(&ours, at, from, to);
        let own_lines = words.lines && !in_one_line(&ours, at);
        let apart = own_lines || ends_before(segments, &ours, at);
        if !is_there_already(&ours, at, new)
            && !changes_a_number(&ours, at, new, &words, apart)
            && !is_another_language(&ours, new, language)
        {
            insert(segments, &ours, at, words);
        }
    }
}

/// Is this place in the middle of a line?
fn in_one_line(ours: &[Unit], at: usize) -> bool {
    at > 0 && at < ours.len() && ours[at - 1].part == ours[at].part
}

/// Does a sentence of the final transcript end in front of this unit?
fn ends_before(segments: &[Segment], ours: &[Unit], at: usize) -> bool {
    let Some(before) = at.checked_sub(1).map(|i| &ours[i]) else {
        return true;
    };
    let line = &segments[before.part].text;
    let same_line = ours.get(at).filter(|after| after.part == before.part);
    line[before.end..same_line.map_or(line.len(), |after| after.start)].contains(is_stop)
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
    /// Whether a sentence or a caption ends there.
    stop_before: bool,
    stop_after: bool,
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
        let pieces: Vec<_> = new
            .chunk_by(|a, b| a.part == b.part)
            .map(|piece| {
                let begins_a_sentence = self.stop(next);
                next += piece.len();
                let (first, last) = (&piece[0], &piece[piece.len() - 1]);
                let caption = self.captions[first.part].0;
                // Up to the next word, or to the end of the caption.
                let (end, end_ms) = match self.units.get(next) {
                    Some(unit) if unit.part == first.part => (unit.start, last.to_ms),
                    _ => (caption.len(), self.captions[first.part].2),
                };
                let all: String = piece.iter().map(|u| u.token.as_str()).collect();
                let mut said = all.clone();
                for phrase in INVENTED {
                    said = said.replace(phrase, "");
                }
                // 「最後まで」 is made up only when it is all that was said.
                let alone = begins_a_sentence && self.stop(next);
                let made_up =
                    alone && said.is_empty() || ALWAYS_INVENTED.iter().any(|p| all.contains(p));
                (!made_up).then(|| (&caption[first.start..end], first.from_ms, end_ms))
            })
            .collect();
        // Next to words that are left out there is a pause.
        let made_up = |piece: Option<&Option<_>>| piece.is_some_and(Option::is_none);
        let whole_captions = self.between(from).is_none() && self.between(to).is_none();
        Words {
            lines: new.iter().map(Unit::weight).sum::<usize>() >= OWN_LINE
                || whole_captions
                || in_a_pause(ours, at, new),
            pause_before: self.pause(from) || made_up(pieces.first()),
            pause_after: self.pause(to) || made_up(pieces.last()),
            stop_before: self.stop(from),
            stop_after: self.stop(to),
            pieces: pieces.into_iter().flatten().collect(),
        }
    }

    /// What stands between this unit and the one before. Nothing when a caption begins here.
    fn between(&self, at: usize) -> Option<&'a str> {
        let (before, after) = (self.units.get(at.checked_sub(1)?)?, self.units.get(at)?);
        (before.part == after.part).then(|| &self.captions[after.part].0[before.end..after.start])
    }

    /// Is there a pause in front of this unit?
    fn pause(&self, at: usize) -> bool {
        self.stop(at) || self.between(at).is_some_and(|t| t.contains(is_punctuation))
    }

    /// Does a sentence end in front of this unit? A Japanese caption has a space there.
    fn stop(&self, at: usize) -> bool {
        self.between(at).is_none_or(|text| {
            text.contains(is_stop)
                || self.units[at - 1].weight() == 1 && text.contains(char::is_whitespace)
        })
    }
}

/// Ends a sentence.
fn is_stop(c: char) -> bool {
    matches!(c, '。' | '.' | '?' | '!' | '．' | '？' | '！')
}

fn is_punctuation(c: char) -> bool {
    !(c.is_alphanumeric() || c.is_whitespace() || is_sign_after(c))
}

/// What can stand behind the last word of a sentence. The signs of 20€ and C++ belong to the word.
fn is_mark(c: char) -> bool {
    is_stop(c)
        || matches!(
            c,
            '、' | ',' | '，' | ':' | ';' | '…' | '-' | '–' | '—' | '〜' | '~' | '・'
        )
}

/// Brackets and quotes. One of a pair is easily lost, so added words come without them.
fn is_bracket(c: char) -> bool {
    matches!(
        c,
        '「'..='】' | '(' | ')' | '（' | '）' | '[' | ']' | '"' | '“' | '”' | '«' | '»'
    )
}

/// Text on both sides of which there is no space.
fn is_japanese(c: char) -> bool {
    is_letter_word(c) || matches!(c, '\u{3001}'..='\u{303f}' | '・' | '\u{ff01}'..='\u{ff60}')
}

/// What stands between two texts in one line.
fn space(left: Option<char>, right: Option<char>) -> &'static str {
    match (left, right) {
        (Some(l), Some(r)) if !(is_japanese(l) || is_japanese(r) || l.is_whitespace()) => " ",
        _ => "",
    }
}

/// Captions in one line of text, with a comma where a Japanese one has a space.
fn one_line<'a>(captions: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for word in captions.flat_map(str::split_whitespace) {
        let word = word.replace(is_bracket, "");
        let (last, first) = (out.chars().last(), word.chars().next());
        out.push_str(match (last, first) {
            (Some(l), Some(r)) if is_letter_word(l) && is_letter_word(r) => "、",
            _ => space(last, first),
        });
        out.push_str(&word);
    }
    out
}

/// Put `new` in front of `ours[at]`. Between two lines, captions that are not the end or the beginning of
/// a sentence there become lines of their own when they are long enough.
fn insert(segments: &mut Vec<Segment>, ours: &[Unit], at: usize, mut new: Words) {
    let before = at.checked_sub(1).map(|i| &ours[i]);
    let after = ours.get(at);
    let same_line = in_one_line(ours, at);
    let one_sentence = new.pieces.len() == 1 && !new.pause_before && !new.pause_after;
    if same_line || !new.lines || one_sentence {
        return insert_text(segments, before, after, &new);
    }
    // From the end again. A caption that goes on in the next line begins it.
    let words = |piece, pause_before, pause_after| Words {
        pieces: vec![piece],
        lines: false,
        pause_before,
        pause_after,
        stop_before: pause_before,
        stop_after: pause_after,
    };
    if let Some(piece) = new.pieces.pop_if(|_| !new.pause_after) {
        insert_text(segments, None, after, &words(piece, true, false));
    }
    let first = (!new.pause_before && !new.pieces.is_empty()).then(|| new.pieces.remove(0));
    let index = after.map_or(segments.len(), |u| u.part);
    // The times of the two transcripts differ a little, but the lines stay in order.
    let mut earliest = index.checked_sub(1).map_or(0, |i| segments[i].start_ms);
    let latest = segments.get(index).map_or(u64::MAX, |s| s.start_ms);
    let lines = new.pieces.iter().map(|&(text, start_ms, end_ms)| {
        let length = end_ms.saturating_sub(start_ms);
        let start_ms = start_ms.min(latest).max(earliest);
        earliest = start_ms;
        Segment {
            idx: 0,
            start_ms,
            end_ms: start_ms + length,
            text: one_line(std::iter::once(text)),
            speaker_id: None,
        }
    });
    segments.splice(index..index, lines);
    if let Some(piece) = first {
        insert_text(segments, before, None, &words(piece, false, true));
    }
}

/// Put `new` into the text of the line of `before` or of `after`.
fn insert_text(segments: &mut [Segment], before: Option<&Unit>, after: Option<&Unit>, new: &Words) {
    let text = one_line(new.pieces.iter().map(|p| p.0));
    let bare = text.trim_end_matches(is_mark);
    if bare.is_empty() {
        return;
    }
    // The words end what was said before, or they begin what comes next.
    let ends = match (before, after) {
        (Some(_), None) => true,
        (Some(b), Some(a)) => {
            let same_line = a.part == b.part;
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
    let first = text.chars().next();
    let gap = |left: Option<char>, right: Option<char>, pause: bool| match (left, right) {
        (Some(l), Some(r)) if pause && is_letter_word(l) && is_letter_word(r) => "、",
        _ => space(left, right),
    };
    if let (true, Some(b)) = (ends, before) {
        let line = &mut segments[b.part].text;
        if after.is_none() && new.stop_before {
            // A sentence of its own at the end of the track.
            line.truncate(line.trim_end().len());
            line.push_str(gap(line.chars().last(), first, true));
            line.push_str(&text);
        } else {
            // Not inside quotes or brackets that end here.
            let end = after
                .filter(|a| a.part == b.part)
                .map_or(line.len(), |a| a.start);
            let rest = &line[b.end..end];
            let quoted = line[..b.end].matches('"').count() % 2 == 1;
            let closing = |c| matches!(c, '」' | '』' | '】' | '）' | ')' | ']' | '”' | '»');
            let quote = rest.find('"').filter(|_| quoted);
            let at = rest.rfind(closing).max(quote).map_or(b.end, |i| {
                b.end + i + rest[i..].chars().next().map_or(0, char::len_utf8)
            });
            let gap = gap(line[..at].chars().last(), first, new.pause_before);
            line.insert_str(at, &format!("{gap}{bare}"));
        }
    } else if let Some(a) = after {
        let line = &mut segments[a.part].text;
        let opening = |c| matches!(c, '「' | '『' | '【' | '（' | '(' | '[' | '“' | '«');
        let at = line[..a.start].trim_end_matches(opening).len();
        let before = space(line[..at].chars().last(), first);
        let gap = gap(
            text.chars().last(),
            line[at..].chars().next(),
            new.pause_after,
        );
        line.insert_str(at, &format!("{before}{text}{gap}"));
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
        // A line without a length would get no speaker.
        assert!(out.iter().all(|line| line.start_ms < line.end_ms));
        // The voice detection found nobody in the whole track.
        assert!(combined(&[], &captions).is_empty());
    }

    #[test]
    fn a_short_reply_does_not_join_the_sentence_of_somebody_else() {
        assert_eq!(
            line("昨日の会議で決めました。", "昨日の会議で決めました。はい。"),
            "昨日の会議で決めました。はい。"
        );
        assert_eq!(
            line("昨日の会議で決めました。", "昨日の会議で決めました はい"),
            "昨日の会議で決めました。はい"
        );
        // The end of a line is often later than its last word.
        let lines = [
            (0, 4_000, "昨日決めました。"),
            (4_000, 9_000, "次の話です。"),
        ];
        let captions = [
            (0, 2_000, "昨日決めました"),
            (2_500, 3_000, "はい。"),
            (4_000, 9_000, "次の話です"),
        ];
        assert_eq!(
            texts(&combined(&lines, &captions)),
            ["昨日決めました。", "はい。", "次の話です。"]
        );
    }

    #[test]
    fn a_long_lost_passage_keeps_its_own_times() {
        let lines = [
            (0, 3_000, "And then the rest."),
            (60_000, 63_000, "So next topic."),
        ];
        let captions = [
            (0, 5_000, "and then the rest is obvious"),
            (8_000, 12_000, "We have a new design."),
            (15_000, 18_000, "It is blue."),
            (58_000, 63_000, "Well so next topic"),
        ];
        let out = combined(&lines, &captions);
        assert_eq!(
            texts(&out),
            [
                "And then the rest is obvious.",
                "We have a new design.",
                "It is blue.",
                "Well So next topic."
            ]
        );
        assert_eq!((out[1].start_ms, out[1].end_ms), (8_000, 12_000));
        assert_eq!((out[2].start_ms, out[2].end_ms), (15_000, 18_000));
    }

    #[test]
    fn a_long_vowel_and_brackets_stay_with_their_word() {
        for (final_text, live, both) in [
            (
                "使うのはサーバー。",
                "使うのはサーバーです",
                "使うのはサーバーです。",
            ),
            (
                "サーバー。再起動します",
                "サーバーを 再起動します",
                "サーバーを。再起動します",
            ),
            (
                "「はい」と言った",
                "彼は「はい」と言った",
                "彼は「はい」と言った",
            ),
            ("彼は言った", "彼は「はい」と言った", "彼ははいと言った"),
            (
                "彼は「はい」。",
                "彼ははいと言った",
                "彼は「はい」と言った。",
            ),
            (
                "彼は「はい。」",
                "彼ははいと言った",
                "彼は「はい。」と言った",
            ),
            (
                "He said \"yes\".",
                "he said yes and left",
                "He said \"yes\" and left.",
            ),
            (
                "It is written in",
                "it is written in C++.",
                "It is written in C++",
            ),
            ("ジョンスミスです", "ジョン・スミスです", "ジョンスミスです"),
            ("ここで話した", "ここで Zoomで話した", "ここでZoomで話した"),
            ("The is open.", "the café is open", "The café is open."),
        ] {
            assert_eq!(line(final_text, live), both);
        }
    }

    #[test]
    fn a_number_stays_as_the_final_transcript_has_it() {
        for (final_text, live) in [
            ("売上は10%です。", "売上は10.5%です"),
            ("We need 1 million dollars.", "we need 1.5 million dollars"),
            ("Let's meet at 10 tomorrow.", "let's meet at 10:30 tomorrow"),
            ("Let's meet at 10 tomorrow.", "let's meet at 10 30 tomorrow"),
            ("予算は十万円です。", "予算は五十万円です"),
            ("It costs 1000 yen.", "it costs 1,000 yen"),
            ("We need 10 people.", "we need 10-15 people"),
            ("We need 10-15 people.", "we need 10 to 15 people"),
            ("We need 10 people.", "we need 10, 15 people"),
            ("We need 10 dollars.", "we need 10 million dollars"),
            ("We need 10.", "we need 10 million"),
            ("Twenty dollars is fine.", "twenty-five dollars is fine"),
            ("あと3日です。", "あと2〜3日です"),
            ("あと3日です。", "あと2、3日です"),
            ("三パーセントです。", "三点五パーセントです"),
            ("十人いました。", "数十人いました"),
            ("5度です。", "マイナス5度です"),
            ("We need 10 people.", "we need 10 to 15 people"),
            ("We need 10〜15 people.", "we need 10 to 15 people"),
            ("増加は10%〜15%です。", "増加は10%から15%です"),
            (
                "One hundred people came.",
                "one hundred and fifty people came",
            ),
            ("あと3日です。", "あと2から3日です"),
            ("あと15人です。", "あと10人から15人です"),
            ("3時です。", "3時半です"),
            ("10万円です。", "10万5千円です"),
            ("3時30分です。", "3時から30分です"),
            ("10人です。", "10数人です"),
            ("10時です。", "10時間です"),
            ("3月です。", "3ヶ月です"),
            ("It was 5 degrees.", "it was negative 5 degrees"),
            (
                "For the new office we need 10",
                "for the new office we need 10. 15 max.",
            ),
            ("売上は10%です。", "売上は10パーセントです"),
            ("It was $20 today.", "it was 20 dollars today"),
        ] {
            assert_eq!(line(final_text, live), final_text);
        }
        for (final_text, live, both) in [
            // The sign of a number comes with it.
            ("The cost was.", "the cost was 20€", "The cost was 20€."),
            (
                "3人で行きます。",
                "3人で一緒に行きます",
                "3人で一緒に行きます。",
            ),
            (
                "The growth was",
                "The growth was 20%.",
                "The growth was 20%",
            ),
            ("It was today", "It was $20 today", "It was $20 today"),
            (
                "The result was today",
                "the result was -$20 today",
                "The result was -$20 today",
            ),
            (
                "差額は出ました。",
                "差額は-¥500と出ました",
                "差額は-¥500と出ました。",
            ),
            (
                "気温は低いです。",
                "気温は-5度と低いです",
                "気温は-5度と低いです。",
            ),
            // Both transcripts end a sentence between the two numbers.
            (
                "We need 10. OK so next topic.",
                "we need 10. 15 is too many. OK so next topic",
                "We need 10. 15 is too many. OK so next topic.",
            ),
            (
                "大事なのはその点。次の話です。",
                "大事なのはその点 一度社内で確認します 次の話です",
                "大事なのはその点。一度社内で確認します、次の話です。",
            ),
        ] {
            assert_eq!(line(final_text, live), both);
        }
        assert_eq!(
            line("参加者は10人です。", "参加者は全部で10人です"),
            "参加者は全部で10人です。"
        );
    }

    #[test]
    fn captions_in_another_language_are_not_added() {
        let english = [(
            0,
            9_000,
            "Our project Apollo starts on Monday with 20 people.",
        )];
        let wrong = [
            (0, 4_000, "アポロのプロジェクトは月曜日に"),
            (4_000, 9_000, "with 20 people. そうですね。"),
            (12_000, 15_000, "それでは始めましょう。"),
        ];
        assert_eq!(texts(&combined(&english, &wrong)), [english[0].2]);
        // The language tells it when there are only a few words.
        let lines_in = |language: &str| {
            let mut transcript = Transcript {
                language: Some(language.into()),
                segments: combined(&[(0, 2_000, "Okay, Apollo.")], &[]),
            };
            let captions = [
                caption(0, 2_000, "okay Apollo"),
                caption(3_000, 5_000, "それでは始めましょう"),
            ];
            add_missing_words(&mut transcript, &captions);
            transcript.segments.len()
        };
        assert_eq!((lines_in("en"), lines_in("ja")), (1, 2));
        let japanese = [(0, 9_000, "アポロの予定です。よろしくお願いします。")];
        let wrong = [
            (0, 9_000, "This is よろしくお願いします"),
            (12_000, 15_000, "We will start next week."),
        ];
        assert_eq!(texts(&combined(&japanese, &wrong)), [japanese[0].2]);
        // One word of the other language changes nothing, but a meeting in both takes both.
        let party = [(0, 5_000, "Let's plan the 飲み会 for Monday with everyone.")];
        let then = (12_000, 15_000, "それでは始めましょう。");
        let live = [
            (0, 5_000, "let's plan the 飲み会 for Monday with everyone"),
            then,
        ];
        assert_eq!(combined(&party, &live).len(), 1);
        let japanese = (20_000, 29_000, "日本語でも少しだけ話しますね。");
        let live = [live[0], then, japanese];
        assert_eq!(
            texts(&combined(&[party[0], japanese], &live)),
            [party[0].2, then.2, japanese.2]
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
            (
                30_000,
                32_000,
                "最後までご視聴いただきありがとうございました。",
            ),
            (34_000, 36_000, "Thank you so much for watching!"),
            (38_000, 40_000, "チャンネル登録お願いします"),
        ];
        assert_eq!(
            texts(&combined(&lines, &captions)),
            ["今日はここまでです。"]
        );
        // In the middle of a sentence it was said.
        assert_eq!(
            line("明日は頑張ります。", "明日は最後まで頑張ります"),
            "明日は最後まで頑張ります。"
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
