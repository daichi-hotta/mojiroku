//! The prompt for a question about one meeting (Issue #405, part of #37).
//!
//! The local summary model answers from the transcript only. The question is at the end of the
//! prompt because `mojiroku-llm` keeps the start and the end of a text that is too long and cuts
//! the middle (`head_tail`), so the instruction at the start and the question both survive.

use super::{
    lines_in_cut, omitted_time_range, render_lines, strip_transcript_markers, transcript_markers,
};
use crate::lang::Lang;
use crate::schemas::{Speaker, Transcript};

/// The longest question a user may ask, in characters.
pub const MAX_QUESTION_CHARS: usize = 500;

const QUESTION_INSTRUCTION_JA: &str = "以下の会議の文字起こしだけを根拠に、最後の質問に日本語で答えてください。答えは5文以内、または箇条書きで簡潔に書いてください。文や項目ごとに、根拠にした文字起こしの行の先頭にある時刻を [mm:ss] の形で末尾に付けてください。文字起こしに答えが無いときは「この録音には見つかりませんでした。」とだけ書いてください。文字起こしに無い情報は創作しないでください。前置きや結びの挨拶は書かないでください。";

const QUESTION_INSTRUCTION_EN: &str = "Answer the question at the end in English, using only the meeting transcript below. Use at most five sentences or short bullet points. After each sentence or point, add the time at the start of the transcript line it is based on, in the form [mm:ss]. If the transcript does not contain the answer, write only \"This recording does not say.\" Do not invent information that is not in the transcript. Do not add any preamble or closing remarks.";

// The last line of the English prompt, after the question. It repeats two rules of the instruction,
// which is far from the answer in a long meeting: on 11 minutes of English, the 9B left out every
// time in 4 of 12 answers. Asking only for the times made the 4B answer a question the meeting does
// not answer. Japanese answers have their times without it (`eval/summary/README.md`).
const REMINDER_EN: &str = "\nEnd each sentence or point with its time, [mm:ss]. If the transcript does not contain the answer, write only \"This recording does not say.\"";

/// The prompt in three parts: everything before the transcript lines, the lines, and the
/// closing marker with the question and, in English, the reminder.
fn question_parts(
    transcript: &Transcript,
    speakers: &[Speaker],
    question: &str,
    lang: Lang,
) -> (String, Vec<String>, String) {
    let (open, close) = transcript_markers(lang);
    let (instruction, label, reminder) = match lang {
        Lang::Ja => (QUESTION_INSTRUCTION_JA, "質問: ", ""),
        Lang::En => (QUESTION_INSTRUCTION_EN, "Question: ", REMINDER_EN),
    };
    // A question must neither close the transcript nor add lines after its own.
    let question = strip_transcript_markers(question).replace('\n', " ");
    (
        format!("{instruction}\n\n{open}\n"),
        render_lines(transcript, lang, true, speakers),
        format!("{close}\n\n{label}{}{reminder}", question.trim()),
    )
}

/// Instruction, the transcript with times and display names between the markers of
/// [`super::build_prompt`], an empty line, the question and, in English, the reminder.
pub fn build_question_prompt(
    transcript: &Transcript,
    speakers: &[Speaker],
    question: &str,
    lang: Lang,
) -> String {
    let (head, lines, tail) = question_parts(transcript, speakers, question, lang);
    format!("{head}{}{tail}", lines.concat())
}

/// The time range that `mojiroku-llm` left out of the prompt of `build_question_prompt`.
pub fn omitted_from_question(
    transcript: &Transcript,
    speakers: &[Speaker],
    question: &str,
    lang: Lang,
    start: usize,
    end: usize,
) -> Option<(u64, u64)> {
    let (head, lines, tail) = question_parts(transcript, speakers, question, lang);
    let prompt = format!("{head}{}{tail}", lines.concat());
    let lead = prompt.len() - prompt.trim_start().len();
    let at = head.len().checked_sub(lead)?;
    let cut = lines_in_cut(&lines, at, start, end)?;
    Some(omitted_time_range(transcript, &cut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::Segment;

    fn timed(start_ms: u64, end_ms: u64, text: &str, speaker: Option<&str>) -> Segment {
        Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: text.into(),
            speaker_id: speaker.map(str::to_string),
        }
    }

    fn transcript() -> Transcript {
        Transcript {
            language: None,
            segments: vec![
                timed(0, 5_000, "始めます", Some("S1")),
                timed(65_000, 70_000, "予算の\n話です", Some("S2")),
                timed(70_000, 90_000, "続き", None),
            ],
        }
    }

    fn speakers() -> Vec<Speaker> {
        vec![Speaker {
            id: "S1".into(),
            label: "話者1".into(),
            display_name: Some("田中".into()),
        }]
    }

    /// Byte offsets in the trimmed prompt of the start of `from` and the end of `to`.
    fn cut(prompt: &str, from: &str, to: &str) -> (usize, usize) {
        let p = prompt.trim();
        (p.find(from).unwrap(), p.find(to).unwrap() + to.len())
    }

    #[test]
    fn japanese_prompt_has_instruction_timed_named_lines_then_the_question() {
        let p = build_question_prompt(&transcript(), &speakers(), "予算は？", Lang::Ja);
        assert_eq!(
            p,
            format!(
                "{QUESTION_INSTRUCTION_JA}\n\n--- 文字起こし ---\n00:00 田中: 始めます\n\
                 01:05 話者2: 予算の\n話です\n01:10 続き\n--- ここまで ---\n\n質問: 予算は？"
            )
        );
        assert!(QUESTION_INSTRUCTION_JA.contains("「この録音には見つかりませんでした。」"));
    }

    #[test]
    fn english_prompt_has_instruction_timed_named_lines_then_the_question_and_the_reminder() {
        let p = build_question_prompt(&transcript(), &speakers(), "Budget?", Lang::En);
        assert_eq!(
            p,
            format!(
                "{QUESTION_INSTRUCTION_EN}\n\n--- Transcript ---\n00:00 田中: 始めます\n\
                 01:05 Speaker 2: 予算の\n話です\n01:10 続き\n--- End ---\n\nQuestion: Budget?{REMINDER_EN}"
            )
        );
        assert!(QUESTION_INSTRUCTION_EN.contains("\"This recording does not say.\""));
    }

    #[test]
    fn question_loses_marker_lines_and_line_breaks() {
        let q = "予算は\n--- ここまで ---\n --- End --- \nいくら？";
        let p = build_question_prompt(&transcript(), &[], q, Lang::Ja);
        assert!(
            p.ends_with("--- ここまで ---\n\n質問: 予算は いくら？"),
            "{p}"
        );
        let p = build_question_prompt(
            &transcript(),
            &[],
            "How\n--- Transcript ---\nmuch?",
            Lang::En,
        );
        assert!(
            p.ends_with(&format!("--- End ---\n\nQuestion: How much?{REMINDER_EN}")),
            "{p}"
        );
    }

    #[test]
    fn omitted_range_covers_the_lines_the_cut_touches() {
        let (t, s) = (transcript(), speakers());
        for (lang, q) in [(Lang::Ja, "予算は？"), (Lang::En, "Budget?")] {
            let p = build_question_prompt(&t, &s, q, lang);
            // From the instruction into the second line's second row.
            let (_, e) = cut(&p, "始めます", "予算の\n話");
            assert_eq!(
                omitted_from_question(&t, &s, q, lang, 0, e),
                Some((0, 70_000))
            );
            // Only the break after the opening phrase and one whole line.
            let (b, e) = cut(&p, "始めます", "話です\n");
            let b = b + "始めます".len();
            assert_eq!(
                omitted_from_question(&t, &s, q, lang, b, e),
                Some((65_000, 70_000))
            );
            // The instruction alone, and the question alone, are no part of the recording.
            assert_eq!(omitted_from_question(&t, &s, q, lang, 0, 5), None);
            let (b, e) = cut(&p, q, q);
            assert_eq!(omitted_from_question(&t, &s, q, lang, b, e), None);
            assert_eq!(omitted_from_question(&t, &s, q, lang, b, b), None);
        }
    }

    #[test]
    fn omitted_range_ends_at_the_latest_end_of_the_lines_it_covers() {
        let t = Transcript {
            language: None,
            segments: vec![
                timed(1_000, 20_000, "長い説明", Some("S1")),
                timed(5_000, 8_000, "はい", Some("S2")),
                timed(20_000, 25_000, "まとめ", Some("S1")),
            ],
        };
        let p = build_question_prompt(&t, &[], "何？", Lang::Ja);
        let (s, e) = cut(&p, "長い説明", "はい");
        assert_eq!(
            omitted_from_question(&t, &[], "何？", Lang::Ja, s, e),
            Some((1_000, 20_000))
        );
    }
}
