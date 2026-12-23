//! Text for dictation into other apps (ADR-0065).
//!
//! The local model may only take words out of what was said and add punctuation. Check that
//! here instead of trusting it: a wrong text would go straight into someone's message.

use crate::lang::Lang;
use crate::Transcript;

/// Below this many characters any amount may be fillers.
const SHORT_TEXT: usize = 12;
/// Words that announce a correction. What follows one must stay.
const CORRECTIONS_JA: &[&str] = &["いや", "違う", "じゃなくて", "じゃない", "ではなく"];
const CORRECTIONS_EN: &[&str] = &["nowait", "waitno", "imean", "scratchthat"];
const FILLERS_JA: &[&str] = &["えーと", "えっと", "あのー", "えー", "うーん", "あ"];
const FILLERS_EN: &[&str] = &["um", "uh"];

/// The transcript as one text, as Whisper wrote it.
pub fn spoken_text(transcript: &Transcript, lang: Lang) -> String {
    let separator = if lang == Lang::En { " " } else { "" };
    let lines: Vec<&str> = transcript
        .segments
        .iter()
        .map(|s| s.text.trim())
        .filter(|text| !text.is_empty())
        .collect();
    lines.join(separator)
}

/// The cleaned text if it says the same as `spoken`, else `None`. It says the same when
/// - every word of it was spoken, in that order;
/// - it keeps at least half of the words of a longer text;
/// - it keeps the point of a number;
/// - where it settles a correction ("A, no wait, B"), it keeps B and, in Japanese, drops A.
pub fn accept_cleaned(spoken: &str, cleaned: &str, lang: Lang) -> Option<String> {
    let cleaned = match_spacing(spoken, cleaned.trim());
    let said = words(spoken);
    let kept = kept_characters(&said, &words(&cleaned))?;
    let kept_count = kept.iter().filter(|k| **k).count();
    if kept_count == 0 || (said.len() >= SHORT_TEXT && kept_count * 2 < said.len()) {
        return None;
    }
    // "3.5" must not become "35".
    if (1..said.len().saturating_sub(1))
        .any(|i| said[i] == '.' && !kept[i] && kept[i - 1] && kept[i + 1])
    {
        return None;
    }
    let (corrections, fillers) = match lang {
        Lang::En => (CORRECTIONS_EN, FILLERS_EN),
        Lang::Ja => (CORRECTIONS_JA, FILLERS_JA),
    };
    for correction in corrections {
        let word: Vec<char> = correction.chars().collect();
        for start in 0..said.len() {
            let end = start + word.len();
            if !said[start..].starts_with(&word) || kept[start..end].contains(&true) {
                continue;
            }
            let after = skip_fillers(&said, end, fillers);
            if after < said.len() && !kept[after] {
                return None;
            }
            // "A、いや B" without the いや would read as a list of A and B. In English these
            // words are also fillers ("it is, I mean, fine"), so A may stay.
            if lang == Lang::Ja && start > 0 && kept[start - 1] {
                return None;
            }
        }
    }
    Some(cleaned)
}

/// The characters that carry meaning, in one form: no spaces, no punctuation, no case or width.
fn words(text: &str) -> Vec<char> {
    let chars: Vec<char> = text
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect();
    let alnum = |i: Option<usize>| {
        i.and_then(|i| chars.get(i))
            .is_some_and(char::is_ascii_alphanumeric)
    };
    let mut out = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let part_of_a_word = c == '.' && alnum(i.checked_sub(1)) && alnum(Some(i + 1));
        let punctuation =
            c.is_whitespace() || "、。，．・…‥「」『』（）“”‘’—–,.!?:;\"'()-".contains(c);
        if part_of_a_word || !punctuation {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// Which characters of `said` are in `cleaned`, or `None` if `cleaned` has any other or another
/// order. Matches from the end, because a correction repeats what it replaces: in "10時、いや
/// 10時半" the kept 10時 is the second one.
fn kept_characters(said: &[char], cleaned: &[char]) -> Option<Vec<bool>> {
    let mut kept = vec![false; said.len()];
    let mut end = said.len();
    for c in cleaned.iter().rev() {
        end = said[..end].iter().rposition(|s| s == c)?;
        kept[end] = true;
    }
    Some(kept)
}

fn skip_fillers(said: &[char], mut at: usize, fillers: &[&str]) -> usize {
    while let Some(filler) = fillers
        .iter()
        .map(|f| f.chars().collect::<Vec<_>>())
        .find(|f| said[at..].starts_with(f))
    {
        at += filler.len();
    }
    at
}

/// Qwen likes to write "Node 20 以上" for "Node 20以上". Take out the spaces it puts between
/// Japanese and Latin characters unless the spoken text has some too.
fn match_spacing(spoken: &str, cleaned: &str) -> String {
    let mixed_space = |chars: &[char], i: usize| {
        chars[i] == ' '
            && i > 0
            && chars.get(i + 1).is_some_and(|next| {
                let previous = chars[i - 1];
                (is_japanese(previous) && next.is_ascii_graphic())
                    || (previous.is_ascii_graphic() && is_japanese(*next))
            })
    };
    let source: Vec<char> = spoken.chars().collect();
    if (0..source.len()).any(|i| mixed_space(&source, i)) {
        return cleaned.to_owned();
    }
    let chars: Vec<char> = cleaned.chars().collect();
    (0..chars.len())
        .filter(|&i| !mixed_space(&chars, i))
        .map(|i| chars[i])
        .collect()
}

fn is_japanese(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '！'..='～')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Segment;

    fn ja(spoken: &str, cleaned: &str) -> Option<String> {
        accept_cleaned(spoken, cleaned, Lang::Ja)
    }

    fn en(spoken: &str, cleaned: &str) -> Option<String> {
        accept_cleaned(spoken, cleaned, Lang::En)
    }

    fn accepted(result: Option<String>, expected: &str) {
        assert_eq!(result.as_deref(), Some(expected));
    }

    #[test]
    fn spoken_text_joins_segments_without_changing_them() {
        let segment = |text: &str| Segment {
            idx: 0,
            start_ms: 0,
            end_ms: 0,
            text: text.into(),
            speaker_id: None,
        };
        let transcript = Transcript {
            language: None,
            segments: vec![segment(" one two "), segment(""), segment("three")],
        };
        assert_eq!(spoken_text(&transcript, Lang::En), "one two three");
        assert_eq!(spoken_text(&transcript, Lang::Ja), "one twothree");
        assert_eq!(spoken_text(&Transcript::default(), Lang::Ja), "");
    }

    // The outputs below are what Qwen3.5 4B and 9B wrote while the instructions were tuned.

    #[test]
    fn fillers_and_settled_corrections_are_accepted() {
        for (spoken, cleaned) in [
            (
                "えーと明日の打ち合わせなんですけど、3時から、あ、違う、4時からに変更してもらえますか",
                "明日の打ち合わせなんですけど、4時からに変更してもらえますか。",
            ),
            ("山田さんに、じゃない、山本さんに確認しておきます", "山本さんに確認しておきます。"),
            ("来週の水曜、いや木曜の午前中に予約お願いします", "来週の木曜の午前中に予約お願いします。"),
            ("明日は10時、いや10時半に来てください", "明日は10時半に来てください。"),
            ("A案、いやB案でいきましょう", "B案でいきましょう。"),
            ("東京駅、違う、えーと、品川駅で待ち合わせ", "品川駅で待ち合わせ。"),
            ("その、その機能は、機能はまだ使えません", "その機能はまだ使えません。"),
        ] {
            accepted(ja(spoken, cleaned), cleaned);
        }
        accepted(
            en(
                "um so I think we should uh ship it on Tuesday no wait Wednesday",
                "So I think we should ship it on Wednesday.",
            ),
            "So I think we should ship it on Wednesday.",
        );
        accepted(
            en("it's I mean fine for now", "It's fine for now."),
            "It's fine for now.",
        );
    }

    #[test]
    fn unsettled_corrections_and_ordinary_words_are_accepted() {
        for (spoken, cleaned) in [
            (
                "東京駅、違う、品川駅で待ち合わせ",
                "東京駅、違う、品川駅で待ち合わせ。",
            ),
            ("いや、それは違うと思う", "それは違うと思う。"),
            (
                "嫌いじゃなくて、むしろ好きなんだよね",
                "嫌いじゃなくて、むしろ好きなんだよね。",
            ),
        ] {
            accepted(ja(spoken, cleaned), cleaned);
        }
    }

    #[test]
    fn a_correction_settled_the_wrong_way_is_refused() {
        // 9B, first instructions: kept Wednesday although the speaker changed it to Thursday.
        assert_eq!(
            ja(
                "来週の水曜、いや木曜の午前中に予約お願いします",
                "来週の水曜の午前中に予約お願いします。"
            ),
            None
        );
        // 4B: now it goes to both people.
        assert_eq!(
            ja(
                "田中さん、いや中田さんに送っといて",
                "田中さん、中田さんに送っといて。"
            ),
            None
        );
        assert_eq!(
            en(
                "ship it on Tuesday no wait Wednesday",
                "Ship it on Tuesday."
            ),
            None
        );
    }

    #[test]
    fn answers_and_added_words_are_refused() {
        assert_eq!(ja("日本の首都はどこですか", "東京です。"), None);
        assert_eq!(en("what's the capital of France", "Paris."), None);
        assert_eq!(ja("明日行きます", "明日は行きます。"), None);
        assert_eq!(ja("Aを見てからBを見る", "Bを見てからAを見る。"), None);
        assert_eq!(en("it costs 3.5 dollars", "It costs 35 dollars."), None);
    }

    #[test]
    fn a_cut_or_empty_text_is_refused() {
        let spoken =
            "今日は新しい画面のデザインを見直していました。明日までに直して、もう一度送ります";
        assert_eq!(ja(spoken, "もう一度送ります。"), None);
        assert_eq!(ja(spoken, "。"), None);
        accepted(ja("えーと、えーと、はい", "はい。"), "はい。");
    }

    #[test]
    fn spaces_added_next_to_latin_words_are_removed() {
        accepted(
            ja(
                "READMEのところにNode 20以上が必要って書いて",
                "README のところに Node 20 以上が必要って書いて。",
            ),
            "READMEのところにNode 20以上が必要って書いて。",
        );
        accepted(
            ja("Node 20 以上が必要", "Node 20 以上が必要。"),
            "Node 20 以上が必要。",
        );
    }

    #[test]
    fn width_and_case_do_not_count_as_changes() {
        accepted(
            ja("ｖ０．１を出します", "V0.1を出します。"),
            "V0.1を出します。",
        );
    }
}
