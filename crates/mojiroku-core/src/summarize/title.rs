//! Automatic recording titles (Issue #4).
//!
//! Prefer calendar titles. Participants rarely say each other's names. Replace only generic
//! recording and meeting titles with the topic. See Issue #4 for 19 real meetings.
//!
//! Build prompts and clean up output here. Run inference separately.

use crate::lang::Lang;
use crate::schemas::{Recording, SourceType, SummaryTemplate, TemplateKind, Transcript};

/// Maximum accepted title length.
fn max_title_chars(lang: Lang) -> usize {
    match lang {
        Lang::Ja => 40,
        Lang::En => 60,
    }
}

/// Three prompts were compared on 19 recordings (Issue #4). Retest changes. Discourage uncertain
/// names to avoid promoting transcription errors and ban dates because Qwen invents them.
const TITLE_INSTRUCTION_JA: &str = "以下の会議の文字起こしに、日本語で短いタイトルを1つだけ付けてください。あとで履歴一覧を眺めたときに、タイトルだけでどの会議だったか思い出せることが目的です。何について話した集まりなのかが一目で分かる言葉を選んでください。会社名・製品名・講義名・イベント名が文字起こしにはっきり出ていれば入れると手がかりになりますが、聞き取りが怪しい語や自信のない固有名詞は使わないでください。日付・曜日・時刻は書かないでください。20文字程度、長くても30文字までにしてください。日本語として自然な言い回しにしてください。文字起こしに無い情報は創作しないでください。前置き・説明・引用符・記号は書かず、タイトルの本文だけを1行で出力してください。";

const TITLE_INSTRUCTION_EN: &str = "Give the meeting transcript below a single short title in English. The goal is that when scanning the history list later, the title alone is enough to remember which meeting this was. Choose words that show at a glance what the meeting was about. If a company, product, course or event name appears clearly in the transcript, including it helps as a cue - but do not use names you are unsure about or that look mis-transcribed. Do not write dates, weekdays or times. Keep it around 40 characters and no longer than 60. Do not invent information that is not in the transcript. Output only the title itself on one line, with no preamble, explanation or quotation marks.";

/// Internal template for title prompts.
///
/// Keep titles out of the user-facing builtin_templates list.
pub fn title_template(lang: Lang) -> SummaryTemplate {
    let (name, prompt) = match lang {
        Lang::Ja => ("タイトル", TITLE_INSTRUCTION_JA),
        Lang::En => ("Title", TITLE_INSTRUCTION_EN),
    };
    SummaryTemplate {
        id: "title".to_string(),
        name: name.to_string(),
        kind: TemplateKind::Summary,
        prompt: prompt.to_string(),
    }
}

/// Default backend names for recordings without a title.
pub const DEFAULT_TITLES: [&str; 8] = [
    "録音",
    "Recording",
    "会議",
    "Meeting",
    "Mac の音声",
    "Mac audio",
    "PC の音声",
    "PC audio",
];

/// Exclude None. Every recording starts with a title, so an absent title means the user cleared it.
pub fn is_default_title(title: Option<&str>) -> bool {
    title.is_some_and(|t| DEFAULT_TITLES.contains(&t.trim()))
}

/// Require enough turns and characters to avoid guessing from short notes.
const AUTO_TITLE_MIN_SEGMENTS: usize = 5;
const AUTO_TITLE_MIN_CHARS: usize = 80;

/// Check eligibility after transcription.
pub fn should_auto_title(rec: &Recording, transcript: &Transcript) -> bool {
    if rec.source_type == SourceType::File || !is_default_title(rec.title.as_deref()) {
        return false;
    }
    let chars: usize = transcript
        .segments
        .iter()
        .map(|s| s.text.trim().chars().count())
        .sum();
    transcript.segments.len() >= AUTO_TITLE_MIN_SEGMENTS && chars >= AUTO_TITLE_MIN_CHARS
}

/// Build the title prompt from a transcript.
pub fn build_title_prompt(transcript: &Transcript, lang: Lang) -> String {
    super::build_prompt(transcript, &title_template(lang), lang)
}

/// Extract one usable title from raw model output.
///
/// Handle failures observed in Issue #4.
///
/// Allow mixed Chinese and English terms. They may be legitimate.
pub fn sanitize_title(raw: &str, lang: Lang) -> Option<String> {
    let body = strip_thinking(raw)?;

    let line = body.lines().map(str::trim).find(|l| !l.is_empty())?;
    // Cloud prompts for minutes can yield Markdown headings or bold text.
    let line = strip_markdown(line);
    let line = strip_markdown(strip_label(line));
    let line = strip_wrappers(line).trim();
    let sentence = is_sentence(line);
    let line = line.trim_end_matches(['。', '.']).trim();
    let max = max_title_chars(lang);
    let line = without_meeting_ending(line);

    if line.is_empty() {
        return None;
    }
    if line.chars().count() <= max {
        return Some(line.to_string());
    }
    // Models list every topic of a long meeting (Issue #462). The start of such a list is a
    // good title. A sentence is an explanation, and a piece of one can say something else.
    if sentence {
        return None;
    }
    shorten_list(line, max).map(str::to_string)
}

/// Cut an ending that every recording could have: 「採用計画について話した会議」 becomes 「採用計画」.
///
/// The prompt asks what the meeting was about, and some replies repeat that wording. In the
/// history list the same words in each title hide the part that differs.
///
/// Leave the title alone when the rest is too short to say anything, or when it is more than a topic:
/// 「予算を決めて採用」 would be left of 「予算を決めて採用について話した会議」.
fn without_meeting_ending(line: &str) -> &str {
    const MIN_TOPIC_CHARS: usize = 4;
    let gathering = strip_one(line, &["です", "でした"]).unwrap_or(line);
    let topic = strip_one(gathering, &["会議", "集まり", "打ち合わせ", "ミーティング"])
        .and_then(|rest| {
            strip_one(
                rest,
                &[
                    "話した",
                    "話し合った",
                    "話す",
                    "話し合う",
                    "議論した",
                    "議論する",
                    "相談した",
                    "相談する",
                    "検討した",
                    "検討する",
                    "の",
                ],
            )
        })
        .and_then(|rest| strip_one(rest, &["について", "に関して"]))
        .map(|rest| match rest.matches('\'').count() > 2 {
            true => rest.trim(), // 'A'と'B'
            false => strip_wrappers(rest.trim_end()).trim(),
        });
    // 「この打ち合わせは採用計画」 is the start of a sentence.
    const OPENINGS: [&str; 8] = [
        "これ",
        "この",
        "こちら",
        "以下",
        "今回",
        "今日",
        "本日",
        "本件",
    ];
    // 「本定例は」, but not 「本番環境は」.
    let this_meeting = |t: &str| {
        let subject = t.split_once('は').map_or("", |(subject, _)| subject);
        subject.starts_with(['本', '当'])
            && [
                "会議",
                "集まり",
                "合わせ",
                "合せ",
                "ミーティング",
                "定例",
                "MTG",
                "面談",
            ]
            .iter()
            .any(|word| subject.ends_with(word))
    };
    let more_than_a_topic = |t: &str| {
        t.contains(['を', 'が', '。'])
            || ["について", "に関して"].iter().any(|w| {
                t.split(w)
                    .skip(1)
                    .any(|rest| !rest.starts_with('の') || rest.starts_with("のみ"))
            })
            || t.starts_with("主に")
            || t.contains('は') && OPENINGS.iter().any(|w| t.starts_with(w))
            || this_meeting(t)
    };
    match topic {
        Some(t) if t.chars().count() >= MIN_TOPIC_CHARS && !more_than_a_topic(t) => t,
        _ => line,
    }
}

/// `text` without the first of `endings` that it has.
fn strip_one<'a>(text: &'a str, endings: &[&str]) -> Option<&'a str> {
    endings.iter().find_map(|e| text.strip_suffix(e))
}

/// Tell an explanation from a title: a 「。」 anywhere, a final "." (the reply may be English
/// under either app language), or a Japanese predicate at the end when the token budget cut
/// off the 「。」.
fn is_sentence(line: &str) -> bool {
    line.contains('。')
        || line.ends_with('.')
        || [
            "ます",
            "ました",
            "です",
            "でした",
            "ません",
            "した",
            "する",
            "している",
            "である",
        ]
        .iter()
        .any(|p| line.ends_with(p))
}

/// Keep the whole leading parts of a list of at least four parts that fit into `max`.
/// Return None when fewer than two parts fit. Separators inside brackets or quotes do not
/// count, and a line whose brackets do not match is left alone.
fn shorten_list(line: &str, max: usize) -> Option<&str> {
    let mut cuts = Vec::new();
    let mut depth = 0i32;
    let mut in_quote = false;
    for (i, c) in line.char_indices() {
        match c {
            '「' | '『' | '【' | '(' | '（' | '“' => depth += 1,
            '」' | '』' | '】' | ')' | '）' | '”' => depth -= 1,
            '"' => in_quote = !in_quote,
            '、' if depth == 0 && !in_quote => cuts.push(i),
            ',' if depth == 0 && !in_quote && line[i + 1..].starts_with(' ') => cuts.push(i),
            _ => {}
        }
        if depth < 0 {
            return None;
        }
    }
    if depth != 0 || in_quote {
        return None;
    }
    if cuts.len() + 1 < 4 {
        return None;
    }
    let fit = cuts
        .iter()
        .take_while(|&&i| line[..i].chars().count() <= max)
        .count();
    if fit < 2 {
        return None;
    }
    Some(line[..cuts[fit - 1]].trim_end())
}

/// Strip reasoning blocks. A missing closing tag means reasoning was cut short.
fn strip_thinking(raw: &str) -> Option<&str> {
    match raw.find("<think>") {
        None => Some(raw),
        Some(_) => raw.split("</think>").nth(1),
    }
}

/// Strip title prefixes in either language.
fn strip_label(line: &str) -> &str {
    for label in ["タイトル:", "タイトル：", "Title:", "title:"] {
        if let Some(rest) = line.strip_prefix(label) {
            return rest.trim();
        }
    }
    line
}

/// Remove leading heading markers and enclosing bold markup.
fn strip_markdown(line: &str) -> &str {
    let s = line.trim_start_matches('#').trim();
    s.strip_prefix("**")
        .and_then(|r| r.strip_suffix("**"))
        .map(str::trim)
        .unwrap_or(s)
}

/// Remove matching outer quotation marks, only when the opening mark's partner is the final
/// character: `「A」、「B」` is a list of quoted parts, not one quoted title.
fn strip_wrappers(line: &str) -> &str {
    let mut s = line;
    for (open, close) in [
        ('「', '」'),
        ('『', '』'),
        ('【', '】'),
        ('"', '"'),
        ('\'', '\''),
        ('“', '”'),
    ] {
        let Some(inner) = s.strip_prefix(open).and_then(|r| r.strip_suffix(close)) else {
            continue;
        };
        if !closes_early(inner, open, close) {
            s = inner.trim();
        }
    }
    s
}

/// Whether the opening mark is closed inside `inner`, before the final character.
fn closes_early(inner: &str, open: char, close: char) -> bool {
    if open == close {
        // Apostrophes inside single quotes are common in English ('Bob's sync').
        return open == '"' && inner.contains(close);
    }
    let mut depth = 0i32;
    for c in inner.chars() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth < 0 {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ja(raw: &str) -> Option<String> {
        sanitize_title(raw, Lang::Ja)
    }

    /// Allow more than 40 characters for English prompts that request up to 60.
    #[test]
    fn english_titles_get_the_longer_limit() {
        let t = "Release checklist review and auto-title rollout"; // 47 chars
        assert_eq!(sanitize_title(t, Lang::En).as_deref(), Some(t));
        assert_eq!(ja(t), None);
        assert_eq!(sanitize_title(&"x".repeat(61), Lang::En), None);
    }

    #[test]
    fn strips_markdown_from_cloud_outputs() {
        assert_eq!(
            ja("# 週次定例の進捗確認").as_deref(),
            Some("週次定例の進捗確認")
        );
        assert_eq!(
            ja("**Weekly sync on release plan**").as_deref(),
            Some("Weekly sync on release plan")
        );
        assert_eq!(
            ja("## **タイトル: 「採用面談」**").as_deref(),
            Some("採用面談")
        );
        assert_eq!(
            sanitize_title("Title: **Weekly sync**", Lang::En).as_deref(),
            Some("Weekly sync")
        );
    }

    // Recorded outputs from Issue #4

    #[test]
    fn accepts_real_outputs_as_is() {
        // Keep a clean single line unchanged.
        assert_eq!(
            ja("インターンシップ面談"),
            Some("インターンシップ面談".to_string())
        );
        assert_eq!(
            ja("作業スケジュール自動生成システム"),
            Some("作業スケジュール自動生成システム".to_string())
        );
    }

    #[test]
    fn keeps_language_defects_by_design() {
        // Allow plausible mixed-language terms.
        assert_eq!(ja("LLM評価軸探讨"), Some("LLM評価軸探讨".to_string()));
        assert_eq!(ja("論文進捗 discuss"), Some("論文進捗 discuss".to_string()));
    }

    #[test]
    fn takes_first_line_when_explanation_follows() {
        assert_eq!(
            ja("開発会議\nこの会議では次期リリースについて話し合われました。"),
            Some("開発会議".to_string())
        );
    }

    #[test]
    fn strips_thinking_block() {
        // Use the answer after the Qwen3 reasoning block.
        assert_eq!(
            ja("<think>\nWe need a short title.\n</think>\n\nインターン面談"),
            Some("インターン面談".to_string())
        );
    }

    #[test]
    fn rejects_unterminated_thinking() {
        // Token budget exhausted before the answer.
        assert_eq!(
            ja("<think>\nWe need to produce a short Japanese title (20-30"),
            None
        );
    }

    #[test]
    fn strips_wrappers_and_labels() {
        assert_eq!(ja("「開発定例」"), Some("開発定例".to_string()));
        assert_eq!(ja("\"開発定例\""), Some("開発定例".to_string()));
        assert_eq!(ja("タイトル: 開発定例"), Some("開発定例".to_string()));
        assert_eq!(ja("タイトル：「開発定例」"), Some("開発定例".to_string()));
        // Remove final punctuation.
        assert_eq!(ja("開発定例。"), Some("開発定例".to_string()));
    }

    #[test]
    fn rejects_empty_and_overlong() {
        assert_eq!(ja(""), None);
        assert_eq!(ja("   \n  "), None);
        assert_eq!(ja("「」"), None);
        // Accept exactly 40 characters and reject 41. A line that is no list has no place
        // to cut, and cutting it anywhere else could change its meaning.
        let forty = "あ".repeat(40);
        assert_eq!(ja(&forty), Some(forty.clone()));
        assert_eq!(ja(&"あ".repeat(41)), None);
    }

    #[test]
    fn cuts_an_ending_that_says_only_that_people_talked() {
        for raw in [
            "新しい採用計画について話した会議",
            "新しい採用計画について話し合った会議。",
            "「新しい採用計画に関して議論したミーティング」",
            "新しい採用計画についての打ち合わせ",
            "「新しい採用計画」について話した会議",
            "新しい採用計画について話した集まりです",
        ] {
            assert_eq!(ja(raw).as_deref(), Some("新しい採用計画"), "{raw}");
        }
        assert_eq!(
            ja("採用計画と研修の日程について話した会議").as_deref(),
            Some("採用計画と研修の日程")
        );
        // The rest fits although the whole line is too long.
        let long = format!("{}について話した会議", "あ".repeat(35));
        assert_eq!(ja(&long), Some("あ".repeat(35)));
        assert_eq!(ja(&format!("{long}です。")), Some("あ".repeat(35)));
        assert_eq!(ja(&format!("これは{long}です。")), None);
        // 「についての」 belongs to a noun, and is no second clause.
        let feedback = "研修資料についてのフィードバックと来月の日程の見直し";
        let long = format!("{feedback}について話し合った会議");
        assert_eq!(ja(&long).as_deref(), Some(feedback));
        // Two quoted topics keep their marks.
        assert_eq!(
            ja("'採用計画'と'研修計画'について話した会議").as_deref(),
            Some("'採用計画'と'研修計画'")
        );
    }

    #[test]
    fn keeps_a_title_that_needs_its_ending() {
        for title in [
            "予算について話した会議",             // too little would be left
            "予算を決めて採用について話した会議", // more than a topic
            "予算について話し、採用について話した会議",
            "これは採用計画について話した会議です",
            "この打ち合わせは採用計画について話した会議です",
            "今回は採用計画について話した会議",
            "主に採用計画について話した会議",
            "本日の会議は採用計画について話した会議",
            "本ミーティングは採用計画について話した会議",
            "当会議は採用計画について話した会議",
            "本定例は採用計画について話した会議",
            "当打ち合わせは採用計画について話した会議",
            "予算についてのみ話し、採用計画について話した会議",
            "「予算」について話した会議",
            "採用計画会議",
            "採用計画の打ち合わせ",
            "会議についての相談",
        ] {
            assert_eq!(ja(title).as_deref(), Some(title));
        }
    }

    // Recorded outputs from Issue #462

    #[test]
    fn shortens_overlong_topic_lists() {
        assert_eq!(
            sanitize_title(
                "Weekly Status Review: Sign-in, Inventory, Invoice, Emails, Search, Access, Admin, Migration, Guide, Load Test, Translation, Backup",
                Lang::En
            )
            .as_deref(),
            Some("Weekly Status Review: Sign-in, Inventory, Invoice, Emails")
        );
        assert_eq!(
            sanitize_title(
                "Office Updates: Coffee, Travel Policy, Internships, Website, Surveys, Fire Drill",
                Lang::En
            )
            .as_deref(),
            Some("Office Updates: Coffee, Travel Policy, Internships, Website")
        );
        assert_eq!(
            ja("コーヒーメーカー修理、出張ルール変更、インターン選考、サイト障害対応、アンケート結果、避難訓練、植木水やり").as_deref(),
            Some("コーヒーメーカー修理、出張ルール変更、インターン選考、サイト障害対応")
        );
    }

    #[test]
    fn shortens_lists_of_quoted_parts() {
        // The outer 「」 belong to the first and last parts, not to the whole line.
        assert_eq!(
            ja("「コーヒーメーカー修理」、「出張ルール変更」、「インターン選考」、「サイト障害対応」、「アンケート」").as_deref(),
            Some("「コーヒーメーカー修理」、「出張ルール変更」、「インターン選考」")
        );
        assert_eq!(
            ja("「開発」、「定例」").as_deref(),
            Some("「開発」、「定例」")
        );
        let quoted = r#""Sign-in", Inventory, Invoice, "Emails""#;
        assert_eq!(sanitize_title(quoted, Lang::En).as_deref(), Some(quoted));
    }

    #[test]
    fn keeps_rejecting_overlong_lines_that_are_no_list_to_cut() {
        // fewer than four parts
        let three = format!(
            "{}、{}、{}",
            "あ".repeat(20),
            "い".repeat(15),
            "う".repeat(15)
        );
        assert_eq!(ja(&three), None);
        // fewer than two parts fit
        let one = format!("{}、い、う、え", "あ".repeat(39));
        assert_eq!(ja(&one), None);
        // a sentence, even when it is a list
        assert_eq!(
            ja("コーヒーメーカー修理、出張ルール変更、インターン選考、サイト障害対応、アンケート結果について話しました。"),
            None
        );
        assert_eq!(
            sanitize_title(
                "The team discussed the sign-in flow, inventory, invoices, emails, and search.",
                Lang::En
            ),
            None
        );
        assert_eq!(
            ja("本日はコーヒーメーカー修理、出張ルール変更、インターン選考、サイト障害対応について議論しました"),
            None
        );
        assert_eq!(
            ja("コーヒーメーカー修理について確認。出張ルール変更、インターン選考、サイト障害対応、アンケート結果"),
            None
        );
        // separators inside brackets or quotes
        assert_eq!(
            sanitize_title(
                "Review of Q3 roadmap (sign-in, inventory, invoices, emails, search) and next steps",
                Lang::En
            ),
            None
        );
        assert_eq!(
            ja("議題「コーヒーメーカー修理、出張ルール変更、インターン選考、サイト障害対応、アンケート結果」の確認"),
            None
        );
        // plain-form Japanese, and English sentences under either language
        assert_eq!(
            ja("本日はコーヒーメーカー修理、出張ルール変更、インターン選考、サイト障害対応について議論した"),
            None
        );
        assert_eq!(
            ja("We discussed login, cart, tax, email, and search."),
            None
        );
        // a list within the limit stays whole
        assert_eq!(
            ja("修理、出張、選考、障害"),
            Some("修理、出張、選考、障害".to_string())
        );
    }

    #[test]
    fn prompt_contains_instruction_and_transcript() {
        use crate::schemas::Segment;
        let t = Transcript {
            language: Some("ja".into()),
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 1000,
                text: "予算の話をしました".into(),
                speaker_id: None,
            }],
        };
        let p = build_title_prompt(&t, Lang::Ja);
        assert!(p.contains("短いタイトルを1つだけ"), "指示が入っていない");
        assert!(p.contains("予算の話をしました"), "文字起こしが入っていない");
        // Keep title generation out of the summary picker.
        assert!(
            !super::super::builtin_templates(Lang::Ja)
                .iter()
                .any(|t| t.id == "title"),
            "title が builtin_templates に混ざっている"
        );
    }

    fn rec(source_type: SourceType, title: Option<&str>) -> Recording {
        Recording {
            id: "r".into(),
            source_type,
            title: title.map(str::to_string),
            duration_ms: 1,
            sample_rate: 16000,
            created_at: String::new(),
        }
    }

    fn transcript(n: usize, text: &str) -> Transcript {
        Transcript {
            language: None,
            segments: (0..n)
                .map(|i| crate::schemas::Segment {
                    idx: i as u32,
                    start_ms: 0,
                    end_ms: 1,
                    text: text.into(),
                    speaker_id: None,
                })
                .collect(),
        }
    }

    #[test]
    fn auto_title_only_replaces_default_names_of_mic_and_meeting_recordings() {
        let long = transcript(6, "今週のリリース範囲を確認しました");
        assert!(should_auto_title(
            &rec(SourceType::Mic, Some("録音")),
            &long
        ));
        assert!(should_auto_title(
            &rec(SourceType::Live, Some("Meeting")),
            &long
        ));
        // a meeting recorded without the microphone (Issue #347)
        assert!(should_auto_title(
            &rec(SourceType::System, Some("Mac の音声")),
            &long
        ));
        assert!(should_auto_title(
            &rec(SourceType::System, Some("Mac audio")),
            &long
        ));
        // a title the user cleared is a choice, not a default
        assert!(!should_auto_title(&rec(SourceType::Mic, None), &long));
        // calendar or hand-written titles and file names stay
        assert!(!should_auto_title(
            &rec(SourceType::Live, Some("週次定例")),
            &long
        ));
        assert!(!should_auto_title(
            &rec(SourceType::File, Some("interview_0918")),
            &long
        ));
        assert!(!should_auto_title(&rec(SourceType::File, None), &long));
    }

    #[test]
    fn auto_title_needs_enough_content() {
        let r = rec(SourceType::Mic, Some("録音"));
        assert!(!should_auto_title(
            &r,
            &transcript(4, "今週のリリース範囲を確認しました")
        ));
        assert!(!should_auto_title(&r, &transcript(6, "はい")));
    }
}
