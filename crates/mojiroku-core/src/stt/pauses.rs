//! Lines without the long pauses in them.
//!
//! Whisper reads the speech with short pauses in place of the real ones (ADR-0031), and a line can begin
//! before such a pause or go on after it. On the recording it then lasts as long as the pause.

use std::ops::Range;

use super::VAD_PAD_MS;
use crate::merge::sure_sentence_ends;
use crate::schemas::Segment;

/// People pause for less than this inside a sentence. The other engine cuts its lines there too.
const LONG_MS: u64 = 1_500;
/// Nobody pauses for this long inside a sentence.
const TOO_LONG_MS: u64 = 5_000;
/// The end of a sentence is estimated from the letters. It can be this far from the pause.
const NEAR_MS: u64 = 800;
/// So little speech beside a pause is a word that Whisper left out, or the edge of another line.
const SCRAP_MS: u64 = 500;

/// Speech without a long pause in it.
#[derive(Clone, Copy)]
struct Block {
    start_ms: u64,
    end_ms: u64,
    /// How long somebody talks in it.
    speech_ms: u64,
}

fn letters(text: &str) -> u64 {
    text.chars().filter(|c| c.is_alphanumeric()).count() as u64
}

fn speech_ms(blocks: &[Block]) -> u64 {
    blocks.iter().map(|block| block.speech_ms).sum()
}

/// The speech in the segment, cut at the long pauses. `speech` has [`VAD_PAD_MS`] on both sides of each part.
fn blocks(segment: &Segment, speech: &[(u64, u64)]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for &(start, end) in speech {
        let (from, to) = (start.max(segment.start_ms), end.min(segment.end_ms));
        if from >= to {
            continue;
        }
        let padding = |inside: bool| if inside { VAD_PAD_MS } else { 0 };
        let talks = (to - from).saturating_sub(padding(from == start) + padding(to == end));
        match blocks.last_mut() {
            Some(last) if from - last.end_ms + 2 * VAD_PAD_MS < LONG_MS => {
                last.end_ms = to;
                last.speech_ms += talks;
            }
            _ => blocks.push(Block {
                start_ms: from,
                end_ms: to,
                speech_ms: talks,
            }),
        }
    }
    blocks
}

/// The segment as one line for each part between long pauses, if a sentence ends there. Where none does, the
/// line keeps its whole text and only the time of the part with more speech, if the other part is a scrap or
/// the pause is too long for a sentence.
pub(super) fn without_pauses(segment: Segment, speech: &[(u64, u64)]) -> Vec<Segment> {
    let blocks = blocks(&segment, speech);
    if blocks.len() < 2 || letters(&segment.text) == 0 {
        return vec![segment];
    }
    let mut lines = Vec::new();
    cut(&segment, 0..segment.text.len(), &blocks, &mut lines);
    lines
}

fn cut(segment: &Segment, range: Range<usize>, blocks: &[Block], lines: &mut Vec<Segment>) {
    let text = &segment.text[range.clone()];
    let all_ms = speech_ms(blocks);
    // When each sentence but the last one ends, in the time with speech.
    let ends: Vec<(usize, u64)> = sure_sentence_ends(text)
        .map(|end| (end, letters(&text[..end])))
        .filter(|&(_, said)| said > 0 && said < letters(text))
        .map(|(end, said)| (end, all_ms * said / letters(text)))
        .collect();
    let nearest = (1..blocks.len())
        .flat_map(|n| ends.iter().map(move |&(end, ms)| (n, end, ms)))
        .map(|(n, end, ms)| (ms.abs_diff(speech_ms(&blocks[..n])), n, end))
        .min()
        .filter(|&(distance, ..)| distance <= NEAR_MS);
    if let Some((_, n, end)) = nearest {
        let end = range.start + end;
        cut(segment, range.start..end, &blocks[..n], lines);
        cut(segment, end..range.end, &blocks[n..], lines);
        return;
    }

    let scrap = (1..blocks.len())
        .map(|n| {
            let pause_ms = blocks[n].start_ms - blocks[n - 1].end_ms + 2 * VAD_PAD_MS;
            let (before, after) = blocks.split_at(n);
            let less = speech_ms(before).min(speech_ms(after));
            (pause_ms, less, before, after)
        })
        .filter(|&(pause_ms, less, ..)| pause_ms >= TOO_LONG_MS || less <= SCRAP_MS)
        .max_by_key(|&(pause_ms, ..)| pause_ms);
    if let Some((_, _, before, after)) = scrap {
        let more = if speech_ms(before) >= speech_ms(after) {
            before
        } else {
            after
        };
        return cut(segment, range, more, lines);
    }

    if let (Some(first), Some(last)) = (blocks.first(), blocks.last()) {
        lines.push(Segment {
            start_ms: first.start_ms,
            end_ms: last.end_ms,
            text: text.trim().to_string(),
            ..segment.clone()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `speech` is without the padding, as somebody talks.
    fn lines(text: &str, time: (u64, u64), speech: &[(u64, u64)]) -> Vec<(u64, u64, String)> {
        let segment = Segment {
            idx: 0,
            start_ms: time.0,
            end_ms: time.1,
            text: text.to_string(),
            speaker_id: None,
        };
        let padded: Vec<_> = speech
            .iter()
            .map(|&(start, end)| (start - VAD_PAD_MS, end + VAD_PAD_MS))
            .collect();
        without_pauses(segment, &padded)
            .into_iter()
            .map(|line| (line.start_ms, line.end_ms, line.text))
            .collect()
    }

    fn line(start_ms: u64, end_ms: u64, text: &str) -> (u64, u64, String) {
        (start_ms, end_ms, text.to_string())
    }

    #[test]
    fn a_line_is_cut_where_a_sentence_ends_at_a_long_pause() {
        let speech = [(1_000, 2_000), (12_000, 15_000)];
        assert_eq!(
            lines(
                "そうですね。では次の議題に進みましょう。",
                (800, 15_200),
                &speech
            ),
            [
                line(800, 2_200, "そうですね。"),
                line(11_800, 15_200, "では次の議題に進みましょう。"),
            ]
        );
        assert_eq!(
            lines(
                "I see. Then let us go on with the budget.",
                (800, 15_200),
                &speech
            ),
            [
                line(800, 2_200, "I see."),
                line(11_800, 15_200, "Then let us go on with the budget."),
            ]
        );
    }

    #[test]
    fn a_line_does_not_begin_or_end_with_a_scrap_beside_a_pause() {
        // It begins at the end of the line before it.
        let speech = [(1_000, 4_000), (9_000, 12_000)];
        assert_eq!(
            lines("では次の議題に進みましょう。", (4_100, 12_200), &speech),
            [line(8_800, 12_200, "では次の議題に進みましょう。")]
        );
        // It ends just after the next one has begun.
        assert_eq!(
            lines("では次の議題に進みましょう。", (800, 8_850), &speech),
            [line(800, 4_200, "では次の議題に進みましょう。")]
        );
    }

    #[test]
    fn a_sentence_with_a_pause_for_thought_stays_one_line() {
        let speech = [(1_000, 3_000), (6_000, 9_000)];
        let text = "来週の会議は、水曜日の午後にしましょう。";
        assert_eq!(lines(text, (800, 9_200), &speech), [line(800, 9_200, text)]);
    }

    #[test]
    fn a_pause_too_long_for_a_sentence_is_not_in_the_line() {
        let speech = [(1_000, 3_500), (43_000, 44_000)];
        let text = "うんうんうんうんうん。";
        assert_eq!(
            lines(text, (800, 44_200), &speech),
            [line(800, 3_700, text)]
        );
    }

    #[test]
    fn a_line_keeps_its_text_and_short_pauses() {
        let text = "はい。わかりました。";
        // A short pause, no pause, no voice detection, and a line without words.
        for speech in [
            &[(1_000, 2_000), (3_000, 4_000)][..],
            &[(1_000, 4_000)],
            &[],
        ] {
            assert_eq!(lines(text, (800, 4_200), speech), [line(800, 4_200, text)]);
        }
        let pause = [(1_000, 2_000), (9_000, 9_900)];
        assert_eq!(lines("…", (800, 10_100), &pause), [line(800, 10_100, "…")]);
        let text = "はい。 わかりました。 では。";
        let cut = lines(text, (800, 10_100), &pause);
        assert_eq!(cut.len(), 2);
        let cut: String = cut.into_iter().map(|(.., text)| text).collect();
        assert_eq!(cut.replace(' ', ""), text.replace(' ', ""));
    }
}
