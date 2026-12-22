//! Check an answer about a meeting against its transcript (Issue #401, part of #37).
//!
//! The model puts the time of a line behind each statement (`金曜に出すことに決まりました [12:34]`).
//! Only times that fit a line of the transcript become sources, and the screen shows that
//! line, never the words of the model.

use serde::Serialize;

use super::{format_clock, speaker_label};
use crate::lang::Lang;
use crate::schemas::{Speaker, Transcript};

const MAX_SOURCES: usize = 8;
const BRACKETS: [(char, char); 3] = [('[', ']'), ('［', '］'), ('【', '】')];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnswerSource {
    pub start_ms: u64,
    pub speaker: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    pub text: String,
    pub sources: Vec<AnswerSource>,
    pub found: bool,
}

/// The sentence the model writes when the transcript has no answer.
pub fn not_found_sentence(lang: Lang) -> &'static str {
    match lang {
        Lang::Ja => "この録音には見つかりませんでした。",
        Lang::En => "This recording does not say.",
    }
}

pub fn parse_answer(
    raw: &str,
    transcript: &Transcript,
    speakers: &[Speaker],
    lang: Lang,
) -> Answer {
    let (text, times) = strip_times(raw);
    let text = text.trim().to_string();
    let mut lines: Vec<usize> = Vec::new();
    for i in times
        .into_iter()
        .filter_map(|secs| line_at(transcript, secs))
    {
        if !lines.contains(&i) && lines.len() < MAX_SOURCES {
            lines.push(i);
        }
    }
    let name_of = |spk: &str| {
        speakers
            .iter()
            .find(|s| s.id == spk)
            .and_then(|s| {
                [s.display_name.as_deref().unwrap_or(""), s.label.as_str()]
                    .into_iter()
                    .find(|n| !n.trim().is_empty())
            })
            .map_or_else(|| speaker_label(spk, lang), str::to_string)
    };
    let sources: Vec<AnswerSource> = lines
        .into_iter()
        .map(|i| &transcript.segments[i])
        .map(|seg| AnswerSource {
            start_ms: seg.start_ms,
            speaker: seg.speaker_id.as_deref().map(name_of),
            text: seg.text.clone(),
        })
        .collect();
    let not_found = [Lang::Ja, Lang::En]
        .into_iter()
        .any(|l| text.starts_with(not_found_sentence(l).trim_end_matches(['。', '.'])));
    Answer {
        found: !sources.is_empty() || !not_found,
        text,
        sources,
    }
}

/// Remove the brackets that hold only times, returning the text and the times in seconds.
fn strip_times(raw: &str) -> (String, Vec<u64>) {
    let mut out = String::with_capacity(raw.len());
    let mut times = Vec::new();
    let mut rest = raw;
    while let Some((i, (open, close))) = rest
        .char_indices()
        .find_map(|(i, c)| BRACKETS.iter().find(|b| b.0 == c).map(|b| (i, *b)))
    {
        out.push_str(&rest[..i]);
        let after = &rest[i + open.len_utf8()..];
        let Some((j, found)) = after
            .find(close)
            .and_then(|j| times_in(&after[..j]).map(|t| (j, t)))
        else {
            out.push(open);
            rest = after;
            continue;
        };
        times.extend(found);
        rest = &after[j + close.len_utf8()..];
        // Leave no double space, no space at the start of a line and none before a full stop.
        if out.is_empty() || out.ends_with([' ', '\n']) {
            rest = rest.trim_start_matches(' ');
        }
        if rest.is_empty() || rest.starts_with(['\n', '\r', '。', '.', '、', ',']) {
            out.truncate(out.trim_end_matches(' ').len());
        }
    }
    out.push_str(rest);
    (out, times)
}

/// The times in one pair of brackets, or `None` when it holds anything else.
fn times_in(inner: &str) -> Option<Vec<u64>> {
    if inner.contains('\n') {
        return None;
    }
    let times = inner
        .split(|c: char| c.is_whitespace() || ",、-–~〜".contains(c))
        .filter(|t| !t.is_empty())
        .map(parse_clock)
        .collect::<Option<Vec<u64>>>()?;
    (!times.is_empty()).then_some(times)
}

/// `mm:ss` (minutes may pass 60, like [`format_clock`]) or `h:mm:ss`, in seconds.
fn parse_clock(s: &str) -> Option<u64> {
    let num = |p: &str| {
        (!p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse::<u64>().ok())
            .flatten()
    };
    let two = |p: &str| num(p).filter(|n| p.len() == 2 && *n < 60);
    match s.split(':').collect::<Vec<_>>()[..] {
        [m, s] => Some(num(m)? * 60 + two(s)?),
        [h, m, s] => Some(num(h)? * 3600 + two(m)? * 60 + two(s)?),
        _ => None,
    }
}

/// The line whose start shows as the same [`format_clock`], else the line spoken at that second.
fn line_at(transcript: &Transcript, secs: u64) -> Option<usize> {
    let clock = format_clock(secs * 1000);
    let segs = &transcript.segments;
    segs.iter()
        .position(|s| format_clock(s.start_ms) == clock)
        .or_else(|| {
            let t = secs * 1000;
            (0..segs.len())
                .filter(|&i| segs[i].start_ms <= t && t < segs[i].end_ms)
                .max_by_key(|&i| segs[i].start_ms)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::Segment;

    fn transcript() -> Transcript {
        let seg = |start_ms, end_ms, text: &str, spk: Option<&str>| Segment {
            idx: 0,
            start_ms,
            end_ms,
            text: text.into(),
            speaker_id: spk.map(str::to_string),
        };
        Transcript {
            language: None,
            segments: vec![
                seg(5_000, 9_000, "では始めます", Some("S1")),
                seg(65_400, 80_000, "資料は金曜に出します", Some("S2")),
                seg(80_000, 90_000, "Let's ship on Friday", None),
                seg(3_725_000, 3_730_000, "最後の確認です", Some("S1")),
            ],
        }
    }

    fn speakers() -> Vec<Speaker> {
        vec![Speaker {
            id: "S2".into(),
            label: String::new(),
            display_name: Some("佐藤".into()),
        }]
    }

    fn parse(raw: &str, lang: Lang) -> Answer {
        parse_answer(raw, &transcript(), &speakers(), lang)
    }

    fn starts(a: &Answer) -> Vec<u64> {
        a.sources.iter().map(|s| s.start_ms).collect()
    }

    #[test]
    fn reads_mm_ss_and_h_mm_ss_in_every_bracket() {
        let a = parse("金曜に出すことに決まりました [01:05]。", Lang::Ja);
        assert_eq!(a.text, "金曜に出すことに決まりました。");
        assert_eq!(starts(&a), [65_400]);
        assert_eq!(starts(&parse("確認 ［62:05］", Lang::Ja)), [3_725_000]);
        assert_eq!(starts(&parse("確認【1:02:05】", Lang::Ja)), [3_725_000]);
        let a = parse("Two lines [00:05, 01:05] and [1:05 - 1:20].", Lang::En);
        assert_eq!(a.text, "Two lines and.");
        assert_eq!(starts(&a), [5_000, 65_400, 80_000]);
        assert_eq!(
            starts(&parse("両方【00:05、01:05】", Lang::Ja)),
            [5_000, 65_400]
        );
        assert_eq!(
            starts(&parse("x [00:05~01:05〜01:20–62:05]", Lang::En)).len(),
            4
        );
    }

    #[test]
    fn other_brackets_stay_in_the_text() {
        for raw in [
            "次回は金曜（15:00）です。",
            "See [note] and [1] here.",
            "期限 [00:05 頃]",
            "x [1:5] [00:60] (00:05)",
        ] {
            let a = parse(raw, Lang::Ja);
            assert_eq!(a.text, raw);
            assert!(a.sources.is_empty() && a.found);
        }
    }

    #[test]
    fn a_time_inside_a_line_finds_the_line_being_spoken() {
        // 01:10 is inside 「資料は金曜に出します」 (01:05.4-01:20); 01:20 starts the next line.
        assert_eq!(starts(&parse("[01:10]", Lang::Ja)), [65_400]);
        assert_eq!(starts(&parse("[01:20]", Lang::En)), [80_000]);
        let a = parse("Nothing then [00:30]. Later [9:00:00].", Lang::En);
        assert_eq!(a.text, "Nothing then. Later.");
        assert!(a.sources.is_empty() && a.found);
    }

    #[test]
    fn removal_keeps_line_breaks_and_bullets() {
        let a = parse(
            "- [00:05] 開始 [00:05]\n- 期限は金曜 [01:05] [01:06] 。\n",
            Lang::Ja,
        );
        assert_eq!(a.text, "- 開始\n- 期限は金曜。");
        assert_eq!(starts(&a), [5_000, 65_400]);
        let a = parse("- We start [00:05]\n  - then ship [01:20], ok", Lang::En);
        assert_eq!(a.text, "- We start\n  - then ship, ok");
    }

    #[test]
    fn sources_keep_answer_order_once_each_at_most_eight() {
        let a = parse("[01:20] [00:05] [01:05] [00:05] [01:20]", Lang::En);
        assert_eq!(starts(&a), [80_000, 5_000, 65_400]);
        let segments = (0..12)
            .map(|i| Segment {
                idx: i,
                start_ms: u64::from(i) * 10_000,
                end_ms: u64::from(i) * 10_000 + 5_000,
                text: format!("line {i}"),
                speaker_id: None,
            })
            .collect();
        let t = Transcript {
            language: None,
            segments,
        };
        let raw = (0..12)
            .map(|i| format!("[{}]", format_clock(i * 10_000)))
            .collect::<String>();
        assert_eq!(
            parse_answer(&raw, &t, &[], Lang::En).sources.len(),
            MAX_SOURCES
        );
    }

    #[test]
    fn speaker_is_display_name_else_default_label() {
        let ja = parse("[00:05][01:05][01:20]", Lang::Ja);
        let names: Vec<_> = ja.sources.iter().map(|s| s.speaker.as_deref()).collect();
        assert_eq!(names, [Some("話者1"), Some("佐藤"), None]);
        assert_eq!(ja.sources[1].text, "資料は金曜に出します");
        let en = parse("[00:05]", Lang::En);
        assert_eq!(en.sources[0].speaker.as_deref(), Some("Speaker 1"));
    }

    #[test]
    fn not_found_needs_the_sentence_and_no_source() {
        for raw in [
            "この録音には見つかりませんでした。",
            "この録音には見つかりませんでした",
            "This recording does not say.",
            "This recording does not say [99:00]",
        ] {
            assert!(!parse(raw, Lang::Ja).found, "{raw}");
            assert!(!parse(raw, Lang::En).found, "{raw}");
        }
        let a = parse("This recording does not say. But [00:05]", Lang::En);
        assert!(a.found && a.sources.len() == 1);
        let a = parse("金曜に決まりました。", Lang::Ja);
        assert!(a.found && a.sources.is_empty());
        assert!(parse("It was Friday.", Lang::En).found);
    }

    #[test]
    fn empty_answer() {
        for lang in [Lang::Ja, Lang::En] {
            let a = parse("", lang);
            assert_eq!((a.text.as_str(), a.sources.len(), a.found), ("", 0, true));
        }
    }
}
