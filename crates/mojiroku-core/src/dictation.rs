//! Text for dictation into other apps (ADR-0065).
//!
//! The local model may only take out fillers, repeated words and the first half of a correction,
//! and add punctuation. `checked_text` puts back every other word that is missing instead of
//! trusting the model: a wrong text would go straight into someone's message.

use crate::lang::Lang;
use crate::Transcript;

/// Words that may go anywhere.
const FILLERS_JA: &[&str] = &[
    "えーと",
    "えーっと",
    "えっと",
    "えっとー",
    "えーとー",
    "ええと",
    "ええっと",
    "えと",
    "えー",
    "うーん",
    "うーんと",
    "あのー",
    "あのう",
    "そのー",
    "んー",
    "んーと",
    "まあ",
    "まー",
    "なんか",
];
const FILLERS_EN: &[&str] = &[
    "um", "umm", "uh", "uhh", "uhm", "er", "erm", "hmm", "mm", "ah",
];
/// Words that are fillers only with a pause on both sides: 「で、」 but not 「3時で」.
const PAUSED_FILLERS_JA: &[&str] = &["あ", "え", "あの", "その", "で", "こう", "ま", "うん"];
const PAUSED_FILLERS_EN: &[&str] = &["oh", "so", "well", "like", "okay", "you know"];
/// Words between a mistake and its correction.
const CORRECTIONS_JA: &[&str] = &[
    "いや",
    "違う",
    "違った",
    "違います",
    "じゃない",
    "じゃないや",
    "じゃなくて",
    "じゃなかった",
    "ではなく",
    "ではなくて",
    "ごめん",
    "ごめんなさい",
    "すみません",
    "間違えた",
    "間違えました",
    "もとい",
    "訂正",
    "やっぱり",
    "やっぱ",
];
const CORRECTIONS_EN: &[&str] = &[
    "no wait",
    "wait no",
    "wait",
    "i mean",
    "scratch that",
    "sorry",
    "no sorry",
    "or rather",
    "actually",
    "actually make it",
    "actually no",
    "no make it",
];
/// The longest mistake that a correction may replace, in tokens (a Japanese character or a word).
const LONGEST_MISTAKE_JA: usize = 12;
const LONGEST_MISTAKE_EN: usize = 6;
/// The longest repeated phrase, in tokens.
const LONGEST_REPEAT: usize = 12;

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

/// The cleaned text with every word that was said, or `None` if it has a word that was not said
/// or another order. Only these may be missing from it:
/// - fillers;
/// - the first copy of a repeated word or phrase;
/// - in "A, no wait, B", the A together with the "no wait". Never the B, and never the "no wait"
///   alone, because "A, B" reads as a list.
///
/// Any other missing word is put back where it was said. A text that lacks more words than it has
/// is refused too.
pub fn checked_text(spoken: &str, cleaned: &str, lang: Lang) -> Option<String> {
    let cleaned = match_spacing(spoken, cleaned.trim());
    let said = tokens(spoken);
    let kept = tokens(&cleaned);
    if kept.is_empty() {
        return None;
    }
    let steps = align(&said, &kept, &cuts(&said, lang))?;

    let mut text = String::new();
    // The end of the last word taken from `cleaned`, and whether a word was put back after it.
    let (mut cleaned_end, mut put_back) = (0, false);
    for step in steps {
        match step {
            Step::Keep(i, j) => {
                let gap = if put_back {
                    gap_before(spoken, &said, i)
                } else {
                    &cleaned[cleaned_end..kept[j].start]
                };
                text.push_str(gap);
                text.push_str(&cleaned[kept[j].start..kept[j].end]);
                (cleaned_end, put_back) = (kept[j].end, false);
            }
            Step::PutBack(i) => {
                if !text.is_empty() {
                    text.push_str(gap_before(spoken, &said, i));
                }
                text.push_str(&spoken[said[i].start..said[i].end]);
                put_back = true;
            }
        }
    }
    text.push_str(&cleaned[cleaned_end..]);
    Some(text)
}

/// A Japanese character, a word in another script, or a number.
struct Token {
    /// Without case, width and apostrophes.
    text: String,
    /// Where it is in the source, in bytes.
    start: usize,
    end: usize,
    /// Punctuation stands before it, or it is the first one.
    pause: bool,
    /// A sentence ended before it.
    new_sentence: bool,
}

fn tokens(source: &str) -> Vec<Token> {
    let chars: Vec<(usize, char)> = source.char_indices().map(|(i, c)| (i, half(c))).collect();
    let in_word = |c: char| c.is_alphanumeric() && !is_japanese(c);
    let mut out: Vec<Token> = Vec::new();
    let (mut pause, mut new_sentence) = (true, false);
    let mut i = 0;
    while i < chars.len() {
        let (start, c) = chars[i];
        if c.is_whitespace() || PUNCTUATION.contains(c) {
            pause |= !c.is_whitespace();
            new_sentence |= "。.!?".contains(c);
            i += 1;
            continue;
        }
        let first = i;
        i += 1;
        // "3.5", "1,500", "main.ts", "10:30" and "don't" are one token, so none of them can turn
        // into another number or word.
        while in_word(c) && i < chars.len() {
            let joins = ".,:'\u{2019}".contains(chars[i].1)
                && chars.get(i + 1).is_some_and(|next| in_word(next.1));
            if !in_word(chars[i].1) && !joins {
                break;
            }
            i += 1;
        }
        out.push(Token {
            text: chars[first..i]
                .iter()
                .filter(|(_, c)| !"'\u{2019}".contains(*c))
                .flat_map(|(_, c)| c.to_lowercase())
                .collect(),
            start,
            end: chars.get(i).map_or(source.len(), |next| next.0),
            pause,
            new_sentence,
        });
        (pause, new_sentence) = (false, false);
    }
    out
}

const PUNCTUATION: &str = "、。，．・…‥「」『』（）“”‘’—–,.!?:;\"'()-";

/// Full-width letters, digits and signs as their ASCII form.
fn half(c: char) -> char {
    match c {
        '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

/// The source between a token and the one before it.
fn gap_before<'a>(source: &'a str, tokens: &[Token], i: usize) -> &'a str {
    let start = if i == 0 { 0 } else { tokens[i - 1].end };
    &source[start..tokens[i].start]
}

/// Where the words of `list` that start at token `at` end. A Japanese word has no pause inside:
/// 「はい、やります」 has no 「いや」.
fn ends<'a>(
    said: &'a [Token],
    at: usize,
    list: &'a [&str],
    lang: Lang,
) -> impl Iterator<Item = usize> + 'a {
    list.iter().filter_map(move |word| {
        let mut end = at;
        let mut rest = *word;
        while !rest.is_empty() {
            let token = said.get(end)?;
            if lang == Lang::Ja && end > at && token.pause {
                return None;
            }
            rest = rest.strip_prefix(token.text.as_str())?;
            // English words end where the token ends.
            if lang == Lang::En && !rest.is_empty() {
                rest = rest.strip_prefix(' ')?;
            }
            end += 1;
        }
        Some(end)
    })
}

/// A piece of the spoken text that may be missing. It starts at the token it is listed under.
struct Cut {
    end: usize,
    /// A mistake with its correction word, and not a filler or a repeat.
    correction: bool,
}

/// The pieces that may be missing, for every token.
fn cuts(said: &[Token], lang: Lang) -> Vec<Vec<Cut>> {
    let (fillers, paused_fillers, corrections, longest_mistake) = match lang {
        Lang::Ja => (
            FILLERS_JA,
            PAUSED_FILLERS_JA,
            CORRECTIONS_JA,
            LONGEST_MISTAKE_JA,
        ),
        Lang::En => (
            FILLERS_EN,
            PAUSED_FILLERS_EN,
            CORRECTIONS_EN,
            LONGEST_MISTAKE_EN,
        ),
    };
    let pause_at = |i: usize| said.get(i).is_none_or(|token| token.pause);
    let filler_cuts: Vec<Vec<usize>> = (0..said.len())
        .map(|i| {
            let mut out: Vec<usize> = ends(said, i, fillers, lang).collect();
            if said[i].pause {
                out.extend(ends(said, i, paused_fillers, lang).filter(|&end| pause_at(end)));
            }
            out
        })
        .collect();
    // Every place reached from `at` by leaving out fillers.
    let after_fillers = |at: usize| {
        let mut reached = vec![at];
        let mut next = 0;
        while next < reached.len() {
            for &end in filler_cuts.get(reached[next]).into_iter().flatten() {
                if !reached.contains(&end) {
                    reached.push(end);
                }
            }
            next += 1;
        }
        reached
    };

    let cut = |end: usize, correction: bool| Cut { end, correction };
    let mut cuts: Vec<Vec<Cut>> = filler_cuts
        .iter()
        .map(|ends| ends.iter().map(|&end| cut(end, false)).collect())
        .collect();
    for i in 0..said.len() {
        // "the uh the": the first copy and the fillers after it.
        for len in 1..=LONGEST_REPEAT.min((said.len() - i) / 2) {
            let copy = &said[i..i + len];
            // 「いろいろ」 is one word, and "5 5" may be part of a number.
            let clear = lang == Lang::En || len >= 3 || said[i + len].pause;
            if copy.iter().all(|t| t.text.chars().all(char::is_numeric)) {
                continue;
            }
            for next in after_fillers(i + len) {
                let same = said
                    .get(next..next + len)
                    .is_some_and(|second| second.iter().zip(copy).all(|(a, b)| a.text == b.text));
                if same && (clear || next > i + len) {
                    cuts[i].push(cut(next, false));
                }
            }
        }
        // "A, no wait, B": i is where the "no wait" starts.
        for correction_end in ends(said, i, corrections, lang) {
            for end in after_fillers(correction_end) {
                if end >= said.len() {
                    continue;
                }
                for mistake in (i.saturating_sub(longest_mistake)..i).rev() {
                    if said[mistake + 1].new_sentence {
                        break;
                    }
                    if starts_word(said, mistake)
                        && !only_noise(said, mistake, i, &filler_cuts, corrections, lang)
                    {
                        cuts[mistake].push(cut(end, true));
                    }
                }
            }
        }
    }
    cuts
}

/// Whether a word can start at this token. In Japanese only a change from hiragana shows it:
/// cutting 「中さん、いや」 out of 「田中さん、いや中さん」 would leave the wrong name.
fn starts_word(said: &[Token], i: usize) -> bool {
    let japanese = |i: usize| said[i].text.chars().next().is_some_and(is_japanese);
    let hiragana = |i: usize| matches!(said[i].text.chars().next(), Some('ぁ'..='ゖ'));
    i == 0 || said[i].pause || !japanese(i) || !japanese(i - 1) || (hiragana(i - 1) && !hiragana(i))
}

/// Whether `from..to` is nothing but fillers and correction words, so it is no mistake to replace.
fn only_noise(
    said: &[Token],
    from: usize,
    to: usize,
    filler_cuts: &[Vec<usize>],
    corrections: &[&str],
    lang: Lang,
) -> bool {
    from == to
        || filler_cuts[from]
            .iter()
            .copied()
            .chain(ends(said, from, corrections, lang))
            .any(|end| end <= to && only_noise(said, end, to, filler_cuts, corrections, lang))
}

enum Step {
    /// A word of the spoken text and the same word in the cleaned text.
    Keep(usize, usize),
    /// A word of the spoken text that the cleaned text should have.
    PutBack(usize),
}

/// Finds every word of `kept` in `said`, in order, so that the fewest words have to be put back.
/// `None` if `kept` has a word that is not there, or lacks more words than it has.
///
/// A correction is only taken out between two words that the model kept. Next to a word that has
/// to be put back, the model did not mean this correction but dropped more than it may.
fn align(said: &[Token], kept: &[Token], cuts: &[Vec<Cut>]) -> Option<Vec<Step>> {
    const NO_WAY: u16 = u16::MAX;
    let same =
        |i: usize, j: usize| i < said.len() && j < kept.len() && said[i].text == kept[j].text;
    // The number of words to put back from said[i] and kept[j] to the end. The last index is 1
    // if the word before was put back.
    let width = kept.len() + 1;
    let at = |i: usize, j: usize, after_put_back: usize| (i * width + j) * 2 + after_put_back;
    let mut cost = vec![NO_WAY; (said.len() + 1) * width * 2];
    cost[at(said.len(), kept.len(), 0)] = 0;
    cost[at(said.len(), kept.len(), 1)] = 0;
    let after_cut = |cost: &[u16], cut: &Cut, j: usize, after_put_back: usize| {
        if !cut.correction {
            cost[at(cut.end, j, after_put_back)]
        } else if after_put_back == 0 && same(cut.end, j) {
            cost[at(cut.end + 1, j + 1, 0)]
        } else {
            NO_WAY
        }
    };
    for i in (0..said.len()).rev() {
        for j in 0..width {
            for after_put_back in 0..2 {
                let mut best = cost[at(i + 1, j, 1)].saturating_add(1);
                if same(i, j) {
                    best = best.min(cost[at(i + 1, j + 1, 0)]);
                }
                for cut in &cuts[i] {
                    best = best.min(after_cut(&cost, cut, j, after_put_back));
                }
                cost[at(i, j, after_put_back)] = best;
            }
        }
    }
    if usize::from(cost[0]) > kept.len() {
        return None;
    }

    let mut steps = Vec::with_capacity(said.len());
    let (mut i, mut j, mut after_put_back) = (0, 0, 0);
    while i < said.len() {
        let best = cost[at(i, j, after_put_back)];
        if same(i, j) && cost[at(i + 1, j + 1, 0)] == best {
            steps.push(Step::Keep(i, j));
            (i, j, after_put_back) = (i + 1, j + 1, 0);
        } else if let Some(cut) = cuts[i]
            .iter()
            .find(|cut| after_cut(&cost, cut, j, after_put_back) == best)
        {
            i = cut.end;
            if cut.correction {
                steps.push(Step::Keep(i, j));
                (i, j) = (i + 1, j + 1);
            }
        } else {
            steps.push(Step::PutBack(i));
            (i, after_put_back) = (i + 1, 1);
        }
    }
    Some(steps)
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
        checked_text(spoken, cleaned, Lang::Ja)
    }

    fn en(spoken: &str, cleaned: &str) -> Option<String> {
        checked_text(spoken, cleaned, Lang::En)
    }

    #[track_caller]
    fn typed(result: Option<String>, expected: &str) {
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

    // Many of the outputs below are what Qwen3.5 4B and 9B wrote while the instructions were tuned.

    #[test]
    fn fillers_repeats_and_settled_corrections_stay_out() {
        for (spoken, cleaned) in [
            (
                "えーと明日の打ち合わせなんですけど、3時から、あ、違う、4時からに変更してもらえますか",
                "明日の打ち合わせなんですけど、4時からに変更してもらえますか。",
            ),
            ("山田さんに、じゃない、山本さんに確認しておきます", "山本さんに確認しておきます。"),
            ("来週の水曜、いや木曜の午前中に予約お願いします", "来週の木曜の午前中に予約お願いします。"),
            ("火曜、あ、ごめん水曜の10時からで", "水曜の10時からで。"),
            ("明日は10時、いや10時半に来てください", "明日は10時半に来てください。"),
            (
                "午前中に、えー、5人で、5人じゃなくて6人で予約お願いします",
                "午前中に、6人で予約お願いします。",
            ),
            ("A案、いやB案でいきましょう", "B案でいきましょう。"),
            ("東京駅、違う、えーと、品川駅で待ち合わせ", "品川駅で待ち合わせ。"),
            ("その、その機能は、機能はまだ使えません", "その機能はまだ使えません。"),
            ("寄りすぎてる気がしていて、で、えーと、余白も違う", "寄りすぎてる気がしていて、余白も違う。"),
            ("えーと、えーと、はい", "はい。"),
        ] {
            typed(ja(spoken, cleaned), cleaned);
        }
        for (spoken, cleaned) in [
            (
                "um so I think we should uh ship it on Tuesday no wait Wednesday",
                "So I think we should ship it on Wednesday.",
            ),
            (
                "let's meet at the station at six uh actually make it six thirty",
                "Let's meet at the station at six thirty.",
            ),
            (
                "so it, you know, handles the uh the empty lines",
                "So it handles the empty lines.",
            ),
            (
                "tell John I mean Jane that it's ready",
                "Tell Jane that it's ready.",
            ),
        ] {
            typed(en(spoken, cleaned), cleaned);
        }
    }

    #[test]
    fn what_the_model_left_as_spoken_stays() {
        for (spoken, cleaned) in [
            (
                "東京駅、違う、品川駅で待ち合わせ",
                "東京駅、違う、品川駅で待ち合わせ。",
            ),
            ("いや、それは違うと思う", "いや、それは違うと思う。"),
            (
                "嫌いじゃなくて、むしろ好きなんだよね",
                "嫌いじゃなくて、むしろ好きなんだよね。",
            ),
        ] {
            typed(ja(spoken, cleaned), cleaned);
        }
    }

    /// Each of these texts would have named the wrong person, day or time.
    #[test]
    fn a_correction_settled_the_wrong_way_is_typed_as_spoken() {
        for (spoken, cleaned, expected) in [
            // 9B, first instructions.
            (
                "来週の水曜、いや木曜の午前中に予約お願いします",
                "来週の水曜の午前中に予約お願いします。",
                "来週の水曜、いや木曜の午前中に予約お願いします。",
            ),
            // 4B: it would go to both people.
            (
                "田中さん、いや中田さんに送っといて",
                "田中さん、中田さんに送っといて。",
                "田中さん、いや中田さんに送っといて。",
            ),
            // The characters of the wrong name are all in the right one.
            (
                "田中さん、いや中田さんに送っといて",
                "田中さんに送っといて。",
                "田中さん、いや中田さんに送っといて。",
            ),
            (
                "田中さん、いや中さんに送っといて",
                "田中さんに送っといて。",
                "田中さん、いや中さんに送っといて。",
            ),
            (
                "13時、いや3時に集合",
                "13時に集合。",
                "13時、いや3時に集合。",
            ),
            ("15日、いや5日です", "15日です。", "15日、いや5日です。"),
            (
                "十三時、いや三時です",
                "十三時です。",
                "十三時、いや三時です。",
            ),
            (
                "火曜、あ、ごめん水曜の10時",
                "火曜の10時。",
                "火曜、ごめん水曜の10時。",
            ),
            (
                "田中さん、えー、いや中田さんに",
                "田中さん、中田さんに",
                "田中さん、いや中田さんに",
            ),
        ] {
            typed(ja(spoken, cleaned), expected);
        }
        typed(
            en(
                "ship it on Tuesday no wait Wednesday",
                "Ship it on Tuesday.",
            ),
            "Ship it on Tuesday no wait Wednesday.",
        );
        typed(
            en("on Monday sorry on Thursday at ten", "On Monday at ten."),
            "On Monday sorry on Thursday at ten.",
        );
        typed(
            en(
                "tell John I mean Jane that it's ready",
                "Tell John, Jane that it's ready.",
            ),
            "Tell John I mean Jane that it's ready.",
        );
    }

    #[test]
    fn missing_words_are_put_back() {
        for (spoken, cleaned, expected) in [
            (
                "それは必要ないです",
                "それは必要です。",
                "それは必要ないです。",
            ),
            // 4B left out the また.
            (
                "直してみて、またスクリーンショットを送ります",
                "直してみて、スクリーンショットを送ります。",
                "直してみて、またスクリーンショットを送ります。",
            ),
            (
                "いろいろありました",
                "いろありました。",
                "いろいろありました。",
            ),
            (
                "3時からです。いや、それは違うと思います",
                "それは違うと思います。",
                "3時からです。いや、それは違うと思います。",
            ),
            ("はい、やります", "ります。", "はい、やります。"),
            ("割引は50%です", "割引は50です。", "割引は50%です。"),
        ] {
            typed(ja(spoken, cleaned), expected);
        }
        typed(en("do not ship it", "Do ship it."), "Do not ship it.");
        typed(en("it actually works", "It works."), "It actually works.");
    }

    #[test]
    fn words_that_were_not_said_are_refused() {
        assert_eq!(ja("日本の首都はどこですか", "東京です。"), None);
        assert_eq!(en("what's the capital of France", "Paris."), None);
        assert_eq!(ja("明日行きます", "明日は行きます。"), None);
        assert_eq!(ja("Aを見てからBを見る", "Bを見てからAを見る。"), None);
        assert_eq!(
            en(
                "tell John I mean Jane that the build is broken",
                "Tell John that Jane said the build is broken."
            ),
            None
        );
    }

    #[test]
    fn a_text_that_lacks_most_words_is_refused() {
        let spoken =
            "今日は新しい画面のデザインを見直していました。明日までに直して、もう一度送ります";
        assert_eq!(ja(spoken, "もう一度送ります。"), None);
        assert_eq!(
            en(
                "can you send the report to the whole team I mean the leads",
                "The leads."
            ),
            None
        );
        assert_eq!(ja("えーと", "。"), None);
    }

    #[test]
    fn a_part_of_a_number_or_word_is_not_that_number_or_word() {
        assert_eq!(ja("15時に行く", "5時に行く。"), None);
        assert_eq!(ja("1500円です", "500円です。"), None);
        assert_eq!(ja("1、2回やる", "12回やる。"), None);
        assert_eq!(en("it costs 3.5 dollars", "It costs 35 dollars."), None);
        assert_eq!(en("I don't think so", "I do think so."), None);
        // Two fives may be two digits of one number.
        typed(
            ja("番号は5、5、2です", "番号は5、2です。"),
            "番号は5、5、2です。",
        );
    }

    #[test]
    fn spaces_added_next_to_latin_words_are_removed() {
        typed(
            ja(
                "READMEのところにNode 20以上が必要って書いて",
                "README のところに Node 20 以上が必要って書いて。",
            ),
            "READMEのところにNode 20以上が必要って書いて。",
        );
        typed(
            ja("Node 20 以上が必要", "Node 20 以上が必要。"),
            "Node 20 以上が必要。",
        );
    }

    #[test]
    fn width_case_and_apostrophes_do_not_count_as_changes() {
        typed(
            ja("ｖ０．１を出します", "V0.1を出します。"),
            "V0.1を出します。",
        );
        typed(en("its fine", "It's fine."), "It's fine.");
    }

    /// Five minutes of speech must not keep the user waiting.
    #[test]
    fn a_long_text_is_checked() {
        let spoken = "えーと今日は新しい画面のデザインを見直していました、".repeat(80);
        let cleaned = "今日は新しい画面のデザインを見直していました。".repeat(80);
        typed(ja(&spoken, &cleaned), &cleaned);
    }
}
