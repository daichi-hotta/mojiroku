//! Lines without the long pauses in them.
//!
//! Whisper reads the speech with short pauses in place of the real ones (ADR-0031), and a line can begin
//! before such a pause or go on after it. On the recording it then lasts as long as the pause.

use std::ops::Range;

use super::VAD_PAD_MS;
use crate::crosstalk::ms_to_say;
use crate::merge::sure_sentence_ends;
use crate::schemas::{Segment, Transcript};

/// People pause for less than this inside a sentence. The other engine cuts its lines there too.
const LONG_MS: u64 = 1_500;
/// Nobody pauses for this long inside a sentence.
const TOO_LONG_MS: u64 = 5_000;
/// The end of a sentence is estimated from the letters. It can be this far from the pause.
const NEAR_MS: u64 = 500;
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

/// The speech in the segment, cut at the long pauses.
fn blocks(segment: &Segment, speech: &[(u64, u64)]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for &(start, end) in speech {
        let (from, to) = (start.max(segment.start_ms), end.min(segment.end_ms));
        if from >= to {
            continue;
        }
        match blocks.last_mut() {
            Some(last) if from - last.end_ms < LONG_MS => {
                last.end_ms = to;
                last.speech_ms += to - from;
            }
            _ => blocks.push(Block {
                start_ms: from,
                end_ms: to,
                speech_ms: to - from,
            }),
        }
    }
    blocks
}

/// Cut the lines at the long pauses in them. `talk_ms` is from [`super::WhisperStt::transcribe_with_talk_times`].
///
/// This has to be the last step. Where a sentence ends is an estimate, so a cut can put a sentence beside the
/// voice of somebody else, and what gives each line its speaker (ADR-0083) or drops the words of the others
/// (ADR-0050) needs the whole time of the line.
pub fn cut_long_pauses(transcript: &mut Transcript, talk_ms: &[(u64, u64)]) {
    let segments = std::mem::take(&mut transcript.segments);
    transcript.segments = segments
        .into_iter()
        .flat_map(|segment| without_pauses(segment, talk_ms))
        .collect();
    // A line can now begin after one that stood behind it.
    transcript.segments.sort_by_key(|segment| segment.start_ms);
}

/// The segment as one line for each part between long pauses, if a sentence ends there. Where none does, the
/// line keeps its whole text and only the time of the part with more speech, if the other part is a scrap or
/// the pause is too long for a sentence.
fn without_pauses(segment: Segment, speech: &[(u64, u64)]) -> Vec<Segment> {
    let blocks = blocks(&segment, speech);
    if letters(&segment.text) == 0 {
        return vec![segment];
    }
    let mut lines = Vec::new();
    cut(&segment, 0..segment.text.len(), &blocks, &mut lines);
    lines
}

/// A long pause and the speech on both sides.
struct Pause<'a> {
    ms: u64,
    before: &'a [Block],
    after: &'a [Block],
}

impl<'a> Pause<'a> {
    fn all(blocks: &'a [Block]) -> impl Iterator<Item = Self> {
        (1..blocks.len()).map(|n| {
            let (before, after) = blocks.split_at(n);
            Pause {
                ms: blocks[n].start_ms - blocks[n - 1].end_ms,
                before,
                after,
            }
        })
    }

    /// The speech on the side with less of it.
    fn less_ms(&self) -> u64 {
        speech_ms(self.before).min(speech_ms(self.after))
    }

    fn side_with_more(&self) -> &'a [Block] {
        if speech_ms(self.before) >= speech_ms(self.after) {
            self.before
        } else {
            self.after
        }
    }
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
    // The sentence end that is nearest to a pause, and how far it is. Both sides have to be long enough for their
    // text: Whisper leaves out words, and then the estimate is far off. People say
    // 「ありがとうございます」 in 0.6 s, which is 1 s for `ms_to_say`.
    let fits = |text: &str, blocks: &[Block]| ms_to_say(text) * 3 <= speech_ms(blocks) * 5;
    let nearest = |pause: &Pause| {
        let at = speech_ms(pause.before);
        ends.iter()
            .filter(|&&(end, _)| {
                fits(&text[..end], pause.before) && fits(&text[end..], pause.after)
            })
            .map(|&(end, ms)| (ms.abs_diff(at), end))
            .min()
    };

    let longest = Pause::all(blocks).max_by_key(|pause| pause.ms);
    let (sentences, side) = match longest {
        // It is not in a sentence, however rough the estimate is.
        Some(pause) if pause.ms >= TOO_LONG_MS => {
            let end = nearest(&pause).map(|(_, end)| end);
            let side = pause.side_with_more();
            (end.map(|end| (end, pause)), Some(side))
        }
        _ => {
            let near = Pause::all(blocks)
                .filter_map(|pause| nearest(&pause).map(|(distance, end)| (distance, end, pause)))
                .filter(|(distance, ..)| *distance <= NEAR_MS)
                .min_by_key(|(distance, ..)| *distance);
            let scrap = Pause::all(blocks)
                .filter(|pause| pause.less_ms() <= SCRAP_MS)
                .max_by_key(|pause| pause.ms);
            (
                near.map(|(_, end, pause)| (end, pause)),
                scrap.map(|pause| pause.side_with_more()),
            )
        }
    };
    if let Some((end, pause)) = sentences {
        let end = range.start + end;
        cut(segment, range.start..end, pause.before, lines);
        cut(segment, end..range.end, pause.after, lines);
        return;
    }
    if let Some(side) = side {
        return cut(segment, range, side, lines);
    }

    let mut line = Segment {
        text: text.trim().to_string(),
        ..segment.clone()
    };
    if let (Some(first), Some(last)) = (blocks.first(), blocks.last()) {
        if first.start_ms - segment.start_ms >= LONG_MS {
            line.start_ms = first.start_ms - VAD_PAD_MS;
        }
        if segment.end_ms - last.end_ms >= LONG_MS {
            line.end_ms = last.end_ms + VAD_PAD_MS;
        }
    }
    lines.push(line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diarization::{DiarizationResult, SpeakerTurn};
    use crate::merge::assign_speakers;

    fn lines(text: &str, time: (u64, u64), speech: &[(u64, u64)]) -> Vec<(u64, u64, String)> {
        let segment = Segment {
            idx: 0,
            start_ms: time.0,
            end_ms: time.1,
            text: text.to_string(),
            speaker_id: None,
        };
        without_pauses(segment, speech)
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
        assert_eq!(
            lines("では次の議題に進みましょう。", (3_700, 12_200), &speech),
            [line(8_800, 12_200, "では次の議題に進みましょう。")]
        );
        // A short sentence is not said in the scrap either.
        let text = "はい。来週の会議は水曜日の午後です。";
        assert_eq!(
            lines(text, (3_900, 12_200), &speech),
            [line(8_800, 12_200, text)]
        );
        assert_eq!(
            lines(text, (4_100, 12_200), &speech),
            [line(8_800, 12_200, text)]
        );
    }

    #[test]
    fn a_short_reply_before_or_after_a_long_pause_keeps_its_time() {
        let speech = [(1_000, 1_400), (21_000, 22_500)];
        assert_eq!(
            lines("はい。ありがとうございます。", (800, 22_700), &speech),
            [
                line(800, 1_600, "はい。"),
                line(20_800, 22_700, "ありがとうございます。"),
            ]
        );
        // Said quickly.
        let speech = [(1_000, 1_450), (21_000, 24_000)];
        assert_eq!(
            lines(
                "そうですね。では次の議題に進みましょう。",
                (800, 24_200),
                &speech
            ),
            [
                line(800, 1_650, "そうですね。"),
                line(20_800, 24_200, "では次の議題に進みましょう。"),
            ]
        );
        let speech = [(1_000, 1_600), (21_000, 24_000)];
        assert_eq!(
            lines(
                "ありがとうございます。では次の議題に進みましょう。",
                (800, 24_200),
                &speech
            ),
            [
                line(800, 1_800, "ありがとうございます。"),
                line(20_800, 24_200, "では次の議題に進みましょう。"),
            ]
        );
        let speech = [(1_000, 2_500), (21_000, 21_400)];
        assert_eq!(
            lines("ありがとうございます。はい。", (800, 21_600), &speech),
            [
                line(800, 2_700, "ありがとうございます。"),
                line(20_800, 21_600, "はい。"),
            ]
        );
    }

    #[test]
    fn a_sentence_is_not_put_where_there_is_no_time_to_say_it() {
        // Whisper left out a reply before the pause.
        let speech = [(1_000, 1_600), (21_000, 25_000)];
        let text = "来週の会議は水曜日です。午後の三時からです。";
        assert_eq!(
            lines(text, (800, 25_200), &speech),
            [line(20_800, 25_200, text)]
        );
    }

    #[test]
    fn a_sentence_ends_at_the_longest_pause_first() {
        let speech = [(1_000, 2_500), (4_500, 6_100), (26_100, 27_600)];
        assert_eq!(
            lines(
                "あの、明日は休みです。ではまた来週お願いします。",
                (800, 27_800),
                &speech
            ),
            [
                line(800, 6_300, "あの、明日は休みです。"),
                line(25_900, 27_800, "ではまた来週お願いします。"),
            ]
        );
    }

    #[test]
    fn the_lines_stay_in_the_order_of_their_times() {
        let segment = |start_ms, end_ms, text: &str| Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: text.to_string(),
            speaker_id: None,
        };
        let mut transcript = Transcript {
            language: None,
            segments: vec![
                segment(0, 41_000, "では次の議題に進みましょう。"),
                segment(20_000, 21_000, "はい。"),
            ],
        };
        cut_long_pauses(
            &mut transcript,
            &[(0, 2_000), (20_000, 21_000), (38_000, 41_000)],
        );
        let starts = transcript.segments.iter().map(|line| line.start_ms);
        assert_eq!(starts.collect::<Vec<_>>(), [20_000, 37_800]);
    }

    #[test]
    fn two_sentences_do_not_stand_on_one_side_of_a_pause_too_long_for_one() {
        // By its letters the question ends 1.5 s before the pause.
        let speech = [(1_000, 6_000), (14_000, 17_000)];
        let question = "この資料を明日までに送ってもらえますか？";
        let answer = "今日の夕方には必ず送りますので少しお待ちください。";
        assert_eq!(
            lines(&format!("{question}{answer}"), (800, 17_200), &speech),
            [line(800, 6_200, question), line(13_800, 17_200, answer)]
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
    fn a_line_with_one_part_does_not_begin_long_before_it() {
        let text = "では次の議題に進みましょう。";
        assert_eq!(
            lines(text, (4_100, 12_200), &[(9_000, 12_000)]),
            [line(8_800, 12_200, text)]
        );
    }

    #[test]
    fn a_short_reply_of_somebody_else_keeps_its_speaker() {
        let question =
            "この資料を明日までに送ってもらえますか、それとも来週の会議のあとでもいいですか？";
        let mut transcript = Transcript {
            language: None,
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 7_500,
                text: format!("{question}え？"),
                speaker_id: None,
            }],
        };
        let talk_ms = [(0, 5_000), (7_000, 7_300)];
        let turn = |id: &str, (start_ms, end_ms)| SpeakerTurn {
            start_ms,
            end_ms,
            speaker_id: id.to_string(),
        };
        let diar = DiarizationResult {
            turns: vec![turn("S1", talk_ms[0]), turn("S2", talk_ms[1])],
            ..Default::default()
        };
        assign_speakers(&mut transcript, &diar);
        cut_long_pauses(&mut transcript, &talk_ms);
        let lines = transcript.segments.iter();
        let lines: Vec<_> = lines
            .map(|line| (line.text.as_str(), line.speaker_id.as_deref()))
            .collect();
        assert_eq!(lines, [(question, Some("S1")), ("え？", Some("S2"))]);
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
