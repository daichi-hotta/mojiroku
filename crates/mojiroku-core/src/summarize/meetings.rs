//! A question about several meetings, answered from their minutes (ADR-0096).
//!
//! The local model reads the minutes one after the other, the oldest first, each under a number. It
//! writes the numbers behind its statements, and only numbers that belong to a meeting count.

use super::strip_transcript_markers;
use crate::lang::Lang;
use serde::Serialize;

/// The most minutes the model reads at once, in bytes. Japanese takes about 0.23 tokens a byte and English
/// about the same, so this stays far below the 32,768 tokens of the smallest context (ADR-0088).
pub const MAX_BYTES: usize = 90_000;

const INSTRUCTION_JA: &str = "以下の会議の議事録だけを根拠に、最後の質問に日本語で答えてください。議事録は日付の古い順に並んでいます。会議によって内容が違うときは、新しい会議の内容を今の答えとし、変わったことも書いてください。答えは5文以内、または箇条書きで簡潔に書いてください。文や項目ごとに、根拠にした会議の番号を [1] の形で末尾に付けてください。違う会議の内容は、1つの文や項目にまとめず、会議ごとに分けて書いてください。議事録に答えが無いときは「選んだ会議の議事録には見つかりませんでした。」とだけ書いてください。議事録に無い情報は創作しないでください。前置きや結びの挨拶は書かないでください。";

// Without the Japanese rule of one meeting per sentence: in English the 4B then missed an answer (ADR-0096).
const INSTRUCTION_EN: &str = "Answer the question at the end in English, using only the minutes of the meetings below. They are in order of date, the oldest first. If meetings differ, give what the newer one says as the answer and say what changed. Use at most five sentences or short bullet points. After each sentence or point, add the number of the meeting it is based on, in the form [1]. If the minutes do not contain the answer, write only \"The minutes of these meetings do not say.\" Do not invent information that is not in the minutes. Do not add any preamble or closing remarks.";

// Only with an imported file among the meetings: its day is the one on which it was added.
const IMPORTED_JA: &str = "日付に「取り込み」とある会議は、録音をアプリに入れた日だけが分かっていて、会議の日は分かりません。並び順だけで新しい会議とは見なさないでください。";
const IMPORTED_EN: &str = " A meeting with \"added\" before its day has only the day on which its recording was put into the app, not the day of the meeting. Do not take it as newer because of its place in the order.";

// Behind the question, as in `question.rs`.
const REMINDER_EN: &str = "\nEnd each sentence or point with the number of its meeting, [1]. If the minutes do not contain the answer, write only \"The minutes of these meetings do not say.\"";

pub struct MeetingMinutes {
    /// Such as `2026-11-05`.
    pub day: String,
    pub title: String,
    pub content: String,
    /// From an audio file: `day` is the one on which it was added, and says so.
    pub imported: bool,
}

impl MeetingMinutes {
    /// What it takes in the prompt, with its header line.
    pub fn size(&self) -> usize {
        self.day.len() + self.title.len() + self.content.len() + 40
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetingsAnswer {
    pub text: String,
    /// The numbers of the meetings that the answer rests on, in the order in which it names them.
    pub meetings: Vec<usize>,
    pub found: bool,
}

fn not_found_sentence(lang: Lang) -> &'static str {
    match lang {
        Lang::Ja => "選んだ会議の議事録には見つかりませんでした。",
        Lang::En => "The minutes of these meetings do not say.",
    }
}

/// How many of `sizes` (bytes, the oldest meeting first) the model reads, counted from the newest. At least one.
pub fn fitting(sizes: &[usize]) -> usize {
    let mut left = MAX_BYTES;
    let n = sizes
        .iter()
        .rev()
        .take_while(|&&size| {
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        })
        .count();
    n.max(1).min(sizes.len())
}

/// Instruction, the minutes under their numbers from 1, the oldest first, and the question.
pub fn build_meetings_prompt(meetings: &[MeetingMinutes], question: &str, lang: Lang) -> String {
    let (instruction, imported, close, label, reminder) = match lang {
        Lang::Ja => (
            INSTRUCTION_JA,
            IMPORTED_JA,
            "--- ここまで ---",
            "質問: ",
            "",
        ),
        Lang::En => (
            INSTRUCTION_EN,
            IMPORTED_EN,
            "--- End ---",
            "Question: ",
            REMINDER_EN,
        ),
    };
    let imported = if meetings.iter().any(|m| m.imported) {
        imported
    } else {
        ""
    };
    let one_line = |text: &str| strip_transcript_markers(text).replace(['\n', '\r'], " ");
    let mut prompt = format!("{instruction}{imported}\n\n");
    for (i, m) in meetings.iter().enumerate() {
        let (n, day, title) = (i + 1, one_line(&m.day), one_line(&m.title));
        prompt += &match lang {
            Lang::Ja => format!("--- 会議 [{n}] {day} {title} ---\n"),
            Lang::En => format!("--- Meeting [{n}] {day} {title} ---\n"),
        };
        prompt += strip_transcript_markers(&m.content).trim();
        prompt += "\n\n";
    }
    prompt.truncate(prompt.trim_end().len());
    format!(
        "{prompt}\n{close}\n\n{label}{}{reminder}",
        one_line(question).trim()
    )
}

/// Reads the numbers of the meetings out of the answer. `count` meetings were in the prompt. The numbers
/// stay in the text, because the list below it shows them too; one that no meeting has goes.
pub fn parse_meetings_answer(raw: &str, count: usize, lang: Lang) -> MeetingsAnswer {
    let mut text = String::with_capacity(raw.len());
    let mut meetings: Vec<usize> = Vec::new();
    let mut rest = raw;
    while let Some(open) = rest.find(['[', '［', '【']) {
        let after = &rest[open..];
        let inner = after.char_indices().nth(1).map_or(after.len(), |(i, _)| i);
        let numbers = after
            .find([']', '］', '】'])
            .and_then(|end| Some((end, numbers_in(&after[inner..end])?)));
        let Some((end, numbers)) = numbers else {
            text.push_str(&rest[..open + inner]);
            rest = &after[inner..];
            continue;
        };
        text.push_str(&rest[..open]);
        let known: Vec<usize> = numbers
            .into_iter()
            .filter(|n| (1..=count).contains(n))
            .collect();
        let shown: Vec<String> = known.iter().map(|n| format!("[{n}]")).collect();
        text.push_str(&shown.concat());
        for n in known {
            if !meetings.contains(&n) {
                meetings.push(n);
            }
        }
        let close = after[end..].chars().next().map_or(0, char::len_utf8);
        rest = &after[end + close..];
    }
    text.push_str(rest);
    let text = text.trim();
    let nothing = [lang, Lang::Ja, Lang::En].into_iter().find_map(|l| {
        let sentence = not_found_sentence(l);
        let behind = text.strip_prefix(sentence.trim_end_matches(['。', '.']))?;
        Some((sentence, behind))
    });
    let Some((sentence, behind)) = nothing else {
        return MeetingsAnswer {
            text: text.to_string(),
            meetings,
            found: true,
        };
    };
    // The models like to put a number behind this sentence.
    if !behind.contains(char::is_alphabetic) {
        return MeetingsAnswer {
            text: sentence.to_string(),
            meetings: Vec::new(),
            found: false,
        };
    }
    // What follows can be what the minutes do not say, or an answer to the other half of the question. With a
    // number it stays as the model wrote it. Without one an answer gets the warning.
    MeetingsAnswer {
        text: text.to_string(),
        found: !meetings.is_empty() || goes_on(behind),
        meetings,
    }
}

/// A full stop after these ends no sentence.
const ABBREVIATIONS_EN: &[&str] = &[
    "apr", "aug", "co", "corp", "dec", "dr", "feb", "fig", "inc", "jan", "jr", "jul", "jun", "ltd",
    "mar", "mr", "mrs", "ms", "no", "nov", "oct", "prof", "sep", "sept", "sr", "st", "vs",
];

/// Whether a further sentence or a contrast follows. A wrong guess only shows or hides a warning.
fn goes_on(behind: &str) -> bool {
    let next_sentence = behind.match_indices(". ").any(|(i, _)| {
        let word = behind[..i]
            .rsplit(|c: char| !c.is_alphanumeric() && c != '.')
            .next()
            .unwrap_or_default();
        // Not after "Mr.", "U.S." or "A.".
        let short = ABBREVIATIONS_EN.contains(&word.to_lowercase().as_str())
            || word
                .split('.')
                .all(|part| part.len() == 1 && part.starts_with(|c: char| c.is_ascii_alphabetic()));
        !short
            && behind[i + 2..]
                .trim_start()
                .starts_with(|c: char| c.is_uppercase() || c.is_numeric())
    });
    let after = |end| behind.split_once(end).map_or("", |(_, more)| more);
    next_sentence
        || ['。', '\n', ';', '；']
            .into_iter()
            .any(|end| after(end).contains(char::is_alphabetic))
        || behind.trim_start().starts_with(['が', 'け'])
        || [" but ", "however", "although", "ただし", "ですが"]
            .into_iter()
            .any(|word| behind.contains(word))
}

/// The numbers in one pair of brackets, or `None` when it holds anything else.
fn numbers_in(inner: &str) -> Option<Vec<usize>> {
    let inner: String = inner
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '－' | '–' | '~' | '〜' | '～' => '-',
            c => c,
        })
        .collect();
    // As in the header lines of the prompt.
    let inner = ["会議", "Meetings", "Meeting"]
        .into_iter()
        .fold(inner, |text, name| text.replace(name, " "));
    let inner = inner
        .split('-')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("-");
    let number = |p: &str| -> Option<usize> {
        p.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| p.parse().ok())
            .flatten()
    };
    let mut numbers = Vec::new();
    for part in inner.split([',', '、', '，', ' ', '　']) {
        if part.is_empty() {
            continue;
        }
        match part.split_once('-') {
            Some((from, to)) => {
                let (from, to) = (number(from)?, number(to)?);
                // More is a year or a price, not meetings.
                if from > to || to - from > 50 {
                    return None;
                }
                numbers.extend(from..=to);
            }
            None => numbers.push(number(part)?),
        }
    }
    (!numbers.is_empty()).then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meeting(day: &str, title: &str, content: &str) -> MeetingMinutes {
        MeetingMinutes {
            day: day.into(),
            title: title.into(),
            content: content.into(),
            imported: false,
        }
    }

    #[test]
    fn the_prompt_numbers_the_minutes_and_ends_with_the_question() {
        let meetings = [
            meeting("2026-10-06", "定例", "## 決定事項\n- 公開は 2 月\n"),
            meeting(
                "2026-11-05",
                "定例\n--- ここまで ---",
                "\n--- ここまで ---\n- 公開は 3 月",
            ),
        ];
        assert_eq!(
            build_meetings_prompt(&meetings, " 公開は\nいつ？ ", Lang::Ja),
            format!(
                "{INSTRUCTION_JA}\n\n--- 会議 [1] 2026-10-06 定例 ---\n## 決定事項\n- 公開は 2 月\n\n\
                 --- 会議 [2] 2026-11-05 定例 ---\n- 公開は 3 月\n--- ここまで ---\n\n質問: 公開は いつ？"
            )
        );
        let p = build_meetings_prompt(&meetings[..1], "When?", Lang::En);
        assert!(p.contains("--- Meeting [1] 2026-10-06 定例 ---\n"));
        assert!(p.ends_with(&format!("--- End ---\n\nQuestion: When?{REMINDER_EN}")));
        let mut added = meeting("2026-11-05 取り込み", "定例", "- 公開は 3 月");
        assert!(!p.contains(IMPORTED_EN));
        added.imported = true;
        for (lang, note) in [(Lang::Ja, IMPORTED_JA), (Lang::En, IMPORTED_EN)] {
            assert!(build_meetings_prompt(&[meeting("", "", ""), added], "?", lang).contains(note));
            added = meeting("added 2026-11-05", "Sync", "");
            added.imported = true;
        }
        for (lang, instruction) in [(Lang::Ja, INSTRUCTION_JA), (Lang::En, INSTRUCTION_EN)] {
            assert!(instruction.contains(not_found_sentence(lang)));
        }
    }

    #[test]
    fn the_newest_minutes_are_read_when_not_all_fit() {
        assert_eq!(fitting(&[]), 0);
        assert_eq!(fitting(&[10, 20, 30]), 3);
        assert_eq!(fitting(&[10, 50_000, 40_000]), 2);
        // An older one that would fit does not jump over one that does not.
        assert_eq!(fitting(&[10, 50_001, 40_000]), 1);
        assert_eq!(fitting(&[10, MAX_BYTES + 1]), 1);
    }

    #[test]
    fn the_answer_names_each_meeting_once_and_only_real_ones() {
        let a = parse_meetings_answer(
            "- 会議 [2] で 3 月に変わりました ［１、２］。\n- 予算は 5 万円【3】 [9]\n- [未定] です",
            3,
            Lang::Ja,
        );
        assert_eq!(a.meetings, [2, 1, 3]);
        assert!(a.found);
        assert_eq!(
            a.text,
            "- 会議 [2] で 3 月に変わりました [1][2]。\n- 予算は 5 万円[3] \n- [未定] です"
        );
        let a = parse_meetings_answer("In March [", 3, Lang::En);
        assert_eq!((a.text.as_str(), a.meetings.len()), ("In March [", 0));
        assert!(a.found);
    }

    #[test]
    fn numbers_are_read_with_the_word_of_the_header_and_as_a_range() {
        let a = parse_meetings_answer("A [会議1、会議 3]。B [2-3]。C [Meeting 4]", 4, Lang::Ja);
        assert_eq!(a.meetings, [1, 3, 2, 4]);
        assert_eq!(a.text, "A [1][3]。B [2][3]。C [4]");
        for range in [
            "[2 - 4]",
            "[会議2〜会議4]",
            "[２－４]",
            "[Meetings 2 – 4]",
            "[2, 3-4]",
        ] {
            assert_eq!(
                parse_meetings_answer(range, 4, Lang::Ja).meetings,
                [2, 3, 4]
            );
        }
        for other in ["[2026-11-05]", "[3-1]", "[1000-3000]", "[-]", "[会議]"] {
            let a = parse_meetings_answer(other, 9, Lang::Ja);
            assert!(a.meetings.is_empty(), "{other}");
            assert_eq!(a.text, other);
        }
    }

    #[test]
    fn an_answer_behind_the_sentence_for_nothing_stays() {
        let raw = "The minutes of these meetings do not say when the office moves, but the budget is 50,000 [2].";
        let a = parse_meetings_answer(raw, 3, Lang::En);
        assert_eq!((a.text.as_str(), a.found), (raw, true));
        assert_eq!(a.meetings, [2]);
        let raw = "選んだ会議の議事録には見つかりませんでした。移転の話はどの会議にもありません。";
        let a = parse_meetings_answer(raw, 3, Lang::Ja);
        assert_eq!((a.text.as_str(), a.found), (raw, true));
        // Without a number it is an answer too, and gets the warning.
        let raw = "The minutes of these meetings do not say when the office moves, but the budget is 50,000.";
        let a = parse_meetings_answer(raw, 3, Lang::En);
        assert!(a.found && a.meetings.is_empty());
        let raw = "The minutes of these meetings do not say who pays but the budget is $500 [1].";
        let a = parse_meetings_answer(raw, 3, Lang::En);
        assert_eq!((a.text.as_str(), a.meetings), (raw, vec![1]));
        for raw in [
            "The minutes of these meetings do not say when, where or how.",
            "The minutes of these meetings do not say who approved the 50,000 yen or 3.5% rule.",
            "The minutes of these meetings do not say whether Acme Inc. signed or Mr. Sato did.",
            "The minutes of these meetings do not say whether Acme Corp. Japan or the U.S. Army did.",
            "The minutes of these meetings do not say whether it is on Nov. 5 (Mr. Sato or Ms. Ito).",
            "The minutes of these meetings do not say whether it is on Mar. 5 or in Fig. 3.",
        ] {
            let a = parse_meetings_answer(raw, 3, Lang::En);
            assert_eq!((a.text.as_str(), a.found), (raw, false));
        }
        let raw = "選んだ会議の議事録には見つかりませんでしたが、予算は 5 万円です [2]。";
        assert_eq!(parse_meetings_answer(raw, 3, Lang::Ja).meetings, [2]);
        // No meeting to show: these get the warning.
        for (raw, lang) in [
            (
                "The minutes of these meetings do not say who approved the 3.5. The budget is 50,000.",
                Lang::En,
            ),
            (
                "The minutes of these meetings do not say who. The budget is 50,000.",
                Lang::En,
            ),
            (
                "The minutes of these meetings do not say. [9] The budget is 50,000.",
                Lang::En,
            ),
            (
                "選んだ会議の議事録には見つかりませんでした [9]が、予算は 5 万円です。",
                Lang::Ja,
            ),
        ] {
            let a = parse_meetings_answer(raw, 3, lang);
            assert!(a.found && a.meetings.is_empty(), "{raw}");
        }
        for (raw, lang) in [
            (
                "The minutes of these meetings do not say when; the budget is 50,000 [2].",
                Lang::En,
            ),
            (
                "The minutes of these meetings do not say. [2] The budget is 50,000 [2].",
                Lang::En,
            ),
            (
                "選んだ会議の議事録には見つかりませんでした [2]が、予算は 5 万円です [2]。",
                Lang::Ja,
            ),
            (
                "選んだ会議の議事録には見つかりませんでした（予算は 5 万円です [2]）。",
                Lang::Ja,
            ),
        ] {
            let a = parse_meetings_answer(raw, 3, lang);
            assert_eq!((a.text.as_str(), a.meetings), (raw, vec![2]));
        }
    }

    #[test]
    fn nothing_found_has_no_meeting() {
        for (raw, lang) in [
            ("選んだ会議の議事録には見つかりませんでした。[9]", Lang::Ja),
            ("The minutes of these meetings do not say. [6]", Lang::En),
            ("The minutes of these meetings do not say", Lang::Ja),
        ] {
            let a = parse_meetings_answer(raw, 10, lang);
            assert!(!a.found && a.meetings.is_empty(), "{raw}");
            assert!(!a.text.contains('['), "{raw}");
        }
    }
}
