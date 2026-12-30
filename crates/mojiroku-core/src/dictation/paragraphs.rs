//! Paragraphs for a long dictation, where the user paused between two sentences.

use super::{spoken_text, typed_text, without_slips, ENDS_SENTENCE};
use crate::lang::Lang;
use crate::merge::is_sure_end;
use crate::schemas::{Segment, Transcript};

/// About two seconds of silence, of which the voice detection counts 0.2 on each side as speech. Between two
/// sentences people breathe for about one.
const PAUSE_MS: u64 = 1_600;
/// A shorter text stays in one piece, or somebody who thinks after each sentence gets a list of them.
const fn shortest(lang: Lang) -> usize {
    match lang {
        Lang::Ja => 60,
        Lang::En => 120,
    }
}

/// Which line breaks a dictation gets.
#[derive(Clone, Copy, Debug, Default)]
pub struct LineBreaks {
    /// Where the user says 「改行」 or "new line".
    pub spoken: bool,
    /// An empty line where a long text has a long pause.
    pub paragraphs: bool,
}

/// What is typed for a dictation: [`typed_text`] of its [`spoken_text`], with an empty line between paragraphs.
/// For `paragraphs` the segments must end where the user stops talking.
pub fn dictated_text(transcript: &Transcript, lang: Lang, breaks: LineBreaks) -> String {
    let mut text = String::new();
    for part in paragraphs(&transcript.segments, lang, breaks) {
        let next = typed_text(&joined(part, lang), lang, breaks.spoken);
        // The user has just said what is to stand here.
        if !(text.is_empty() || text.ends_with('\n') || next.starts_with('\n')) {
            text.push_str("\n\n");
        }
        text.push_str(&next);
    }
    text
}

fn paragraphs(segments: &[Segment], lang: Lang, breaks: LineBreaks) -> Vec<&[Segment]> {
    let (mut found, mut start) = (Vec::new(), 0);
    let end = if breaks.paragraphs { segments.len() } else { 0 };
    for at in 1..end {
        if ends_paragraph(&segments[start..at], &segments[at..], lang, breaks.spoken) {
            found.push(&segments[start..at]);
            start = at;
        }
    }
    found.push(&segments[start..]);
    found
}

fn ends_paragraph(before: &[Segment], after: &[Segment], lang: Lang, spoken: bool) -> bool {
    let (Some(last), Some(next)) = (before.last(), after.first()) else {
        return false;
    };
    if next.start_ms < last.end_ms + PAUSE_MS {
        return false;
    }
    let (text, next) = (joined(before, lang), joined(after, lang));
    // A line that the user began by voice counts from there.
    let typed = typed_text(&text, lang, spoken);
    let line = typed.rsplit('\n').next().unwrap_or_default();
    let letters = line.chars().filter(|c| c.is_alphanumeric()).count();
    // `tidy_text` corrects nothing beyond the end of a sentence, so it can work on each part. An "um" is none.
    letters >= shortest(lang)
        && ends_sentence(&text, &next)
        && !without_slips(&next, lang).is_empty()
}

/// Whether the user ended a sentence before the pause. A paragraph too few is better than one inside a sentence.
fn ends_sentence(text: &str, next: &str) -> bool {
    // The pause stands between the two like a space: "OK!" is no part of a name here.
    let is_end = |next: &str| is_sure_end((text, &format!(" {next}")));
    // After a full stop and a pause they need no comma to begin a sentence. 「ということです」 begins none.
    let goes_over = ["ということで", "というわけで"].iter().any(|word| {
        next.strip_prefix(word).is_some_and(|rest| {
            !rest.starts_with(['す', 'し', 'は', 'も', 'あ'])
                && !rest.starts_with("ござ")
                && is_end(rest)
        })
    });
    text.ends_with(|c| ENDS_SENTENCE.contains(super::half(c)))
        && (is_end(next) || text.ends_with('。') && goes_over)
}

fn joined(segments: &[Segment], lang: Lang) -> String {
    let segments = segments.to_vec();
    spoken_text(
        &Transcript {
            language: None,
            segments,
        },
        lang,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: LineBreaks = LineBreaks {
        spoken: true,
        paragraphs: true,
    };

    /// Each text with the pause before it, in seconds.
    fn said(parts: &[(f64, &str)]) -> Transcript {
        let mut end_ms = 0;
        let segment = |&(pause, text): &(f64, &str)| {
            let start_ms = end_ms + (pause * 1000.0) as u64;
            end_ms = start_ms + 1000;
            Segment {
                idx: 0,
                start_ms,
                end_ms,
                text: text.into(),
                speaker_id: None,
            }
        };
        Transcript {
            language: None,
            segments: parts.iter().map(segment).collect(),
        }
    }

    const LONG_JA: &str = "先週の打ち合わせで話した新しい倉庫の件ですが、見積もりが三社から届いたので、金額と納期を表にまとめて共有フォルダに置きました。来週の月曜日までに目を通して、気になるところを教えてください。";
    const LONG_EN: &str = "The three offers for the new storage room came in yesterday, and I have put the prices and the delivery dates into a table in the shared folder. Please have a look before Monday and tell me what you think about them.";

    #[test]
    fn a_long_pause_after_a_long_text_starts_a_paragraph() {
        let next = "あと、金曜日の歓迎会は七時からです。";
        let text = |pause| dictated_text(&said(&[(0.0, LONG_JA), (pause, next)]), Lang::Ja, BOTH);
        assert_eq!(text(2.5), format!("{LONG_JA}\n\n{next}"));
        assert_eq!(text(1.0), format!("{LONG_JA}{next}"));
        let transcript = said(&[(0.0, LONG_EN), (2.5, "The party is at seven.")]);
        let text = |paragraphs| {
            let breaks = LineBreaks { paragraphs, ..BOTH };
            dictated_text(&transcript, Lang::En, breaks)
        };
        assert_eq!(text(true), format!("{LONG_EN}\n\nThe party is at seven."));
        assert_eq!(text(false), format!("{LONG_EN} The party is at seven."));
    }

    #[test]
    fn other_pauses_start_none() {
        let half = LONG_JA.trim_end_matches("教えてください。");
        for parts in [
            // Short sentences, each after a thought.
            [(0.0, "了解です。"), (4.0, "明日送ります。")],
            // In the middle of a sentence.
            [(0.0, half), (4.0, "教えてください。")],
            // Nothing follows.
            [(0.0, LONG_JA), (4.0, "えーと。")],
        ] {
            let text = dictated_text(&said(&parts), Lang::Ja, BOTH);
            assert!(!text.contains('\n'), "{text}");
        }
        let nothing = dictated_text(&Transcript::default(), Lang::Ja, BOTH);
        assert_eq!(nothing, "");
        // The mark ends no sentence.
        for (more, next) in [
            ("And I was thinking...", "We should wait."),
            ("For the rest please ask Dr.", "Smith."),
        ] {
            let parts = [(0.0, LONG_EN), (0.5, more), (3.0, next)];
            let text = dictated_text(&said(&parts), Lang::En, BOTH);
            assert_eq!(text, format!("{LONG_EN} {more} {next}"));
        }
        let parts = [
            (0.0, LONG_JA),
            (0.5, "行けますか？"),
            (3.0, "と聞きました。"),
        ];
        let text = dictated_text(&said(&parts), Lang::Ja, BOTH);
        assert_eq!(text, format!("{LONG_JA}行けますか？と聞きました。"));
    }

    #[test]
    fn a_pause_inside_a_sentence_starts_none_after_its_marks() {
        for (long, last, next, is_new) in [
            (LONG_JA, "以上です。", "ということで次の話です。", true),
            (LONG_JA, "明日は行けない。", "と言っていました。", false),
            (LONG_JA, "明日は来られない。", "ということです。", false),
            (LONG_JA, "全員は無理です。", "というわけではない。", false),
            (LONG_JA, "OK!", "次の話です。", true),
            (LONG_JA, "「無理です。」", "の一言でした。", false),
            (LONG_EN, "That is all.", "The next point is short.", true),
            (LONG_EN, "That is great!", "The next point is short.", true),
            (LONG_EN, "We meet at 3 p.m.", "on Monday.", false),
            (LONG_EN, "\"Can you come?\"", "she asked me.", false),
        ] {
            let lang = if long == LONG_JA { Lang::Ja } else { Lang::En };
            let transcript = said(&[(0.0, long), (0.5, last), (3.0, next)]);
            let text = dictated_text(&transcript, lang, BOTH);
            assert_eq!(text.contains("\n\n"), is_new, "{text}");
        }
    }

    #[test]
    fn a_spoken_line_break_beside_the_pause_is_the_only_one() {
        let parts = [(0.0, LONG_JA), (3.0, "改行。"), (3.0, "次です。")];
        let text = dictated_text(&said(&parts), Lang::Ja, BOTH);
        assert_eq!(text, format!("{LONG_JA}\n次です。"));
        // The line after it is short.
        let parts = [
            (0.0, LONG_JA),
            (0.5, "改行。"),
            (0.5, "牛乳を買う。"),
            (3.0, "卵も買う。"),
        ];
        let text = dictated_text(&said(&parts), Lang::Ja, BOTH);
        assert_eq!(text, format!("{LONG_JA}\n牛乳を買う。卵も買う。"));
    }
}
