//! Summary providers. Use the local llama.cpp sidecar by default.

pub mod answer;
pub mod byok;
pub mod custom;
pub mod minutes;
pub mod question;
pub mod source_line;
pub mod title;

pub use byok::{AnthropicSummarizer, OpenAiSummarizer};
pub use minutes::{finish_summary, format_clock, parse_action_items, with_omission_note};
pub use title::{
    build_title_prompt, is_default_title, sanitize_title, should_auto_title, title_template,
    DEFAULT_TITLES,
};

use crate::error::Result;
use crate::lang::{default_speaker_label, Lang};
use crate::merge::SELF_SPEAKER_ID;
use crate::schemas::{Speaker, Summary, SummaryTemplate, TemplateKind, Transcript};
use std::ops::Range;

/// Summary provider interface.
pub trait SummarizeProvider {
    fn summarize(&self, transcript: &Transcript, template: &SummaryTemplate) -> Result<Summary>;
}

// Minutes have three sections for decisions, to-dos and discussion flow.
const MINUTES_INSTRUCTION_JA: &str = "以下の会議の文字起こしから、日本語で議事録を作成してください。次の3つの見出しをこの順で使い、簡潔にまとめてください。\n# 決まったこと\n決まったことの箇条書き。\n# やること\n誰かがこれからすること（「やります」「金曜までに終わらせます」など）を、1件ずつ全部書く箇条書き。決まったことと重なるものも書いてください。「- 内容（担当: 名前、期限: 期限）」の形で、例:「- パンフレットを印刷する（担当: ○○、期限: ○月○日）」。担当と期限は分かるときだけ添えてください。\n# 話の流れ\n話題ごとに「- mm:ss 話題の要点」の形の箇条書き。mm:ss は、その話題が始まった文字起こしの行の先頭にある時刻です。\n何も決まらなかったときだけ、その見出しに「なし」と書いてください（その場合も、やることは書きます）。誰も何も引き受けなかったときだけ、その見出しに「やることなし」と書いてください。文字起こしに無い情報は創作しないでください。前置きや結びの挨拶（「承知しました」「以上です」等）は書かず、見出しと内容のみを出力してください。";
const SUMMARY_INSTRUCTION_JA: &str = "以下の会議の文字起こしを、日本語で3〜6個の箇条書きに要約してください。重要な結論を優先し、相槌や言い淀みは省いてください。文字起こしに無い情報は創作しないでください。前置きは書かず、箇条書きのみを出力してください。";
const ACTION_INSTRUCTION_JA: &str = "以下の会議の文字起こしから、誰かがこれからすること（「やります」「金曜までに終わらせます」など）だけを、1件ずつ全部、日本語の箇条書きにしてください。「- 内容（担当: 名前、期限: 期限）」の形で、例:「- パンフレットを印刷する（担当: ○○、期限: ○月○日）」。担当と期限は分かるときだけ添えてください。やることが1つも無いときだけ「なし」とだけ書いてください。文字起こしに無い情報は創作しないでください。前置きは書かず、箇条書き（または「なし」）のみを出力してください。";

// Retest changes against Qwen2.5-7B Q4_K_M for structure, repetition and accuracy. Even reminders
// to copy dates made the model invent dates, so avoid mentioning them.
// 2026-12 (Issue #222): the minutes moved to Decisions / To-dos / Flow. The owner/due wording
// is the one the spike above kept ("when they are mentioned"); no other date rule is added.
// The example line is what makes the models put the owner and the due date where
// `minutes::parse_action_items` finds them (Issue #190, numbers in eval/summary/README.md). It must
// not hold a name or a date that could be true: with 山田 in it, the 9B once made 山田 the owner of
// three to-dos of a speaker whose name nobody said.
// The Japanese text also gives examples of a promise. Without them, the 9B wrote 「なし」 for a meeting
// full of promises. In English, asking for to-dos that are also decisions made the 4B write "None".
// The two headings have different words for "nothing". With 「なし」 or "None" for both, a model that
// wrote it under the decisions mostly repeated it under the to-dos. The Japanese decisions keep 「なし」:
// with 「決定なし」 the 9B made up decisions for small talk. And the sentence says 「その見出し」: with
// 「決まったこと」 in it, the 9B wrote 「なし」 more often for a meeting that had confirmed four things.
// In a real meeting people agree without saying that something is decided. With "If nothing was decided,
// write only", the 4B said "No decisions" for such a passage (`en-materials`) with a probability of 41%.
// Naming such agreements and asking for "No decisions" only if there were none helps on both models.
// The Japanese action item template asks in the same words. With 「担当者: 内容（期限）」, the owner before
// the task, the 4B gave tasks to the wrong speaker. English keeps the older words: with an example like
// the one above, the 9B wrote "None" for a meeting with twelve promises.
const MINUTES_INSTRUCTION_EN: &str = "From the meeting transcript below, write meeting minutes in English. Use exactly these three headings in this order and keep it concise.\n# Decisions\nBullet points of what was decided, including what the group agreed on without calling it a decision.\n# To-dos\nBullet points in the form \"- task (owner: name, due: date)\", for example \"- Print the brochures (owner: NAME, due: DATE)\"; include the owner and due date only when they are mentioned.\n# Flow\nOne bullet per topic in the form \"- mm:ss what was discussed\", where mm:ss is the time at the start of the transcript line where the topic begins.\nWrite \"No decisions\" under Decisions only if the group agreed on nothing at all; such a meeting can still have to-dos. Only if nobody has to do anything, write \"No to-dos\" under To-dos. Do not invent information that is not in the transcript. Do not add any preamble or closing remarks - output only the headings and their content.";
const SUMMARY_INSTRUCTION_EN: &str = "Summarize the meeting transcript below into 3-6 bullet points in English. Prioritize the important conclusions and leave out filler and back-channel remarks. Do not invent information that is not in the transcript. Output only the bullet points, with no preamble.";
const ACTION_INSTRUCTION_EN: &str = "From the meeting transcript below, extract only the action items (things somebody has to do) as bullet points in English. Use the format \"Owner: task (due date)\" when possible. If there are none, write only \"None\". Do not invent information that is not in the transcript. Output only the bullet points (or \"None\"), with no preamble.";

/// Built-in minutes, summary and action item templates.
pub fn builtin_templates(lang: Lang) -> Vec<SummaryTemplate> {
    let (minutes, summary, actions) = match lang {
        Lang::Ja => (
            ("議事録", MINUTES_INSTRUCTION_JA),
            ("要約", SUMMARY_INSTRUCTION_JA),
            ("アクションアイテム", ACTION_INSTRUCTION_JA),
        ),
        Lang::En => (
            ("Minutes", MINUTES_INSTRUCTION_EN),
            ("Summary", SUMMARY_INSTRUCTION_EN),
            ("Action Items", ACTION_INSTRUCTION_EN),
        ),
    };
    vec![
        SummaryTemplate {
            id: "minutes".into(),
            name: minutes.0.into(),
            kind: TemplateKind::Minutes,
            prompt: minutes.1.into(),
        },
        SummaryTemplate {
            id: "summary".into(),
            name: summary.0.into(),
            kind: TemplateKind::Summary,
            prompt: summary.1.into(),
        },
        SummaryTemplate {
            id: "action_items".into(),
            name: actions.0.into(),
            kind: TemplateKind::ActionItems,
            prompt: actions.1.into(),
        },
    ]
}

/// Look up by template ID, falling back to minutes.
pub fn template_by_id(id: &str, lang: Lang) -> SummaryTemplate {
    builtin_templates(lang)
        .into_iter()
        .find(|t| t.id == id)
        .unwrap_or_else(|| builtin_templates(lang).remove(0))
}

/// A built-in or custom template by id. Unlike [`template_by_id`], an unknown id (including a
/// deleted `custom:` one) is `None`, so it never silently becomes the minutes.
pub fn resolve_template(
    id: &str,
    lang: Lang,
    customs: &[custom::CustomTemplate],
) -> Option<SummaryTemplate> {
    if let Some(t) = builtin_templates(lang).into_iter().find(|t| t.id == id) {
        return Some(t);
    }
    customs
        .iter()
        .find(|t| t.id == id)
        .map(|t| SummaryTemplate {
            id: t.id.clone(),
            name: t.name.clone(),
            kind: TemplateKind::Custom,
            prompt: t.prompt.clone(),
        })
}

/// The template a summary of `id` uses (Issue #318). A built-in id never reads
/// `summary_templates.json`, so a broken file does not stop the minutes. For any other id a
/// broken file is `error.template.unreadable` and an id that is not stored is
/// `error.template.not_found`.
pub fn load_template(data_dir: &std::path::Path, id: &str, lang: Lang) -> Result<SummaryTemplate> {
    if let Some(t) = resolve_template(id, lang, &[]) {
        return Ok(t);
    }
    let customs = custom::load(data_dir)?;
    resolve_template(id, lang, &customs)
        .ok_or_else(|| crate::error::CoreError::Db("error.template.not_found".into()))
}

/// Transcript markers of both languages. A custom prompt may not contain them as lines.
const TRANSCRIPT_MARKERS: [&str; 4] = [
    "--- 文字起こし ---",
    "--- ここまで ---",
    "--- Transcript ---",
    "--- End ---",
];

/// `prompt` without the lines that equal a transcript marker. Used both when a custom template
/// is saved and when its prompt is built, so a saved prompt always keeps an instruction.
pub(crate) fn strip_transcript_markers(prompt: &str) -> String {
    prompt
        .lines()
        .filter(|l| !TRANSCRIPT_MARKERS.contains(&l.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Convert speaker IDs to localized numbered labels.
fn speaker_label(spk: &str, lang: Lang) -> String {
    spk.strip_prefix('S')
        .filter(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        .map(|n| default_speaker_label(n, lang))
        .unwrap_or_else(|| spk.to_string())
}

/// Minutes in which the speaker `id` had only the default label of either language, with `name` in its
/// place. `None` when nothing changes.
///
/// 「話者2人」 is a number of people, and 「話者2と3」 names two speakers, so both stay.
pub(crate) fn name_label(text: &str, id: &str, name: &str) -> Option<String> {
    // Before a digit, a list of speakers goes on.
    const JOINS: [&str; 7] = ["と", "、", "・", ",", "&", "and ", "or "];
    let number = id.strip_prefix('S')?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digit = |rest: &str| rest.trim_start().starts_with(|c: char| c.is_ascii_digit());
    let stays = |rest: &str| {
        let join = |join: &str| rest.trim_start().strip_prefix(join).is_some_and(digit);
        rest.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '人' | '名'))
            || JOINS.iter().any(|j| join(j))
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['話', 'S']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        // The model also writes 「話者 2」.
        let label = ["話者", "話者 ", "Speaker "]
            .iter()
            .find_map(|label| from.strip_prefix(label)?.strip_prefix(number));
        if let Some(after) = label.filter(|after| !stays(after)) {
            out.push_str(name);
            rest = after;
        } else {
            let first = from.chars().next().map_or(0, char::len_utf8);
            out.push_str(&from[..first]);
            rest = &from[first..];
        }
    }
    out.push_str(rest);
    (out != text).then_some(out)
}

/// Render transcript text with speaker labels when available.
pub fn transcript_to_text(transcript: &Transcript, lang: Lang) -> String {
    render_transcript(transcript, lang, false, &[])
}

/// [`transcript_to_text`] with each line prefixed by its speaker's display name, or the saved
/// label when there is none. An id missing from `speakers` keeps the default label. MCP clients
/// read this (Issue #291); the summary prompt keeps using [`transcript_to_text`].
pub fn transcript_with_speaker_names(
    transcript: &Transcript,
    lang: Lang,
    speakers: &[Speaker],
) -> String {
    render_transcript(transcript, lang, false, speakers)
}

/// Each line's start time as the minutes prompt writes it, for [`finish_summary`] (Issue #506).
/// `omitted` are the [`omitted_lines`]: the model cannot copy a time it never saw. The cut is often
/// inside the first of them, so that line's time counts as seen. A time that somebody also says, as in
/// "by 10:30", is left out: it can be a real due time.
pub fn line_starts(transcript: &Transcript, omitted: Option<Range<usize>>) -> Vec<String> {
    let unseen = omitted.map_or(0..0, |lines| lines.start + 1..lines.end);
    let segments = transcript.segments.iter().enumerate();
    let seen = segments.filter(|(i, _)| !unseen.contains(i));
    let said: Vec<u64> = seen
        .clone()
        .flat_map(|(_, seg)| minutes::said_times(&seg.text))
        .collect();
    seen.filter(|(_, seg)| !said.contains(&(seg.start_ms / 1000)))
        .map(|(_, seg)| format_clock(seg.start_ms))
        .collect()
}

/// `with_times` puts each line's start time (`mm:ss`, [`format_clock`]) in front of it. The
/// minutes use it. Each Flow item starts with the timestamp of its first line.
/// So does a custom template whose instruction asks for `mm:ss`, such as a copy of the minutes.
fn render_transcript(
    transcript: &Transcript,
    lang: Lang,
    with_times: bool,
    speakers: &[Speaker],
) -> String {
    render_lines(transcript, lang, with_times, speakers).concat()
}

/// One string per segment, each ending in `\n` (the segment's text may hold more).
pub(crate) fn render_lines(
    transcript: &Transcript,
    lang: Lang,
    with_times: bool,
    speakers: &[Speaker],
) -> Vec<String> {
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
    let mut lines = Vec::with_capacity(transcript.segments.len());
    for seg in &transcript.segments {
        let mut s = String::new();
        if with_times {
            s.push_str(&format_clock(seg.start_ms));
            s.push(' ');
        }
        match &seg.speaker_id {
            Some(spk) => s.push_str(&format!("{}: {}\n", name_of(spk), seg.text)),
            None => {
                s.push_str(&seg.text);
                s.push('\n');
            }
        }
        lines.push(s);
    }
    lines
}

/// The lines of the transcript that `mojiroku-llm` left out of a summary, also those it cut into.
///
/// `start..end` are the byte offsets of its `omitted bytes` line, counted in the trimmed
/// [`build_prompt_with_names`] of the same transcript, speakers, template and language. `None` when
/// the cut touches no line.
pub fn omitted_lines(
    transcript: &Transcript,
    speakers: &[Speaker],
    template: &SummaryTemplate,
    lang: Lang,
    start: usize,
    end: usize,
) -> Option<Range<usize>> {
    let prompt = build_prompt_with_names(transcript, speakers, template, lang);
    let lead = prompt.len() - prompt.trim_start().len();
    let lines = render_lines(
        transcript,
        lang,
        prompt_with_times(template),
        &named(speakers, lang),
    );
    let body_len: usize = lines.iter().map(String::len).sum();
    // The transcript sits right before the closing marker, at the end of the prompt.
    let close_len = prompt.len() - prompt.rfind('\n')? - 1;
    let at = (prompt.len() - close_len - body_len).checked_sub(lead)?;
    lines_in_cut(&lines, at, start, end)
}

/// The `lines` that `start..end` touches, where the first line begins at byte `at`. Shared by
/// [`omitted_lines`] and [`question::omitted_from_question`].
pub(crate) fn lines_in_cut(
    lines: &[String],
    mut at: usize,
    start: usize,
    end: usize,
) -> Option<Range<usize>> {
    let mut cut: Option<Range<usize>> = None;
    for (i, line) in lines.iter().enumerate() {
        // A line whose text is all there is complete, even if its line break is not.
        let (line_start, text_end) = (at, at + line.len() - 1);
        at += line.len();
        if line_start < end && text_end > start {
            cut = Some(cut.map_or(i, |lines| lines.start)..i + 1);
        }
    }
    cut
}

/// The part of the recording with these lines, as (start, end) in ms: from the start of the first
/// line to the latest end, which need not be the last one's when two people talk at once.
pub fn omitted_time_range(transcript: &Transcript, lines: &Range<usize>) -> (u64, u64) {
    let cut = &transcript.segments[lines.clone()];
    let end = cut.iter().map(|seg| seg.end_ms).max();
    (cut[0].start_ms, end.unwrap_or(cut[0].end_ms))
}

fn prompt_with_times(template: &SummaryTemplate) -> bool {
    match template.kind {
        TemplateKind::Minutes => true,
        // A copy of the minutes asks for these times; without them the model invents them.
        TemplateKind::Custom => asks_for_line_times(&template.prompt),
        _ => false,
    }
}

/// Whether a custom instruction asks for `mm:ss`, ignoring case and full-width forms, so
/// 「mm：ss」 or 「ｍｍ：ｓｓ」 typed with a Japanese IME and `MM:SS` count too.
fn asks_for_line_times(prompt: &str) -> bool {
    let normalized: String = prompt
        .chars()
        .map(|c| match c {
            // Full-width ASCII (U+FF01..U+FF5E) sits 0xFEE0 above its ASCII form.
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect();
    normalized.contains("mm:ss")
}

/// The speakers with a name, and the user, who is 「自分」 without one. The others get the default label
/// in the language of the prompt, which their saved label need not have.
fn named(speakers: &[Speaker], lang: Lang) -> Vec<Speaker> {
    let me = match lang {
        Lang::Ja => "自分",
        Lang::En => "Me",
    };
    let name = |s: &Speaker| {
        let name = s.display_name.as_deref().filter(|n| !n.trim().is_empty());
        name.or_else(|| (s.id == SELF_SPEAKER_ID).then_some(me))
            .map(str::to_string)
    };
    let with_name = |s: &Speaker| {
        name(s).map(|name| Speaker {
            display_name: Some(name),
            ..s.clone()
        })
    };
    speakers.iter().filter_map(with_name).collect()
}

/// The lines that open and close the transcript in a prompt of `lang`.
pub(crate) fn transcript_markers(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::Ja => ("--- 文字起こし ---", "--- ここまで ---"),
        Lang::En => ("--- Transcript ---", "--- End ---"),
    }
}

/// Combine instructions and transcript into a user prompt, with the default speaker labels. For a
/// cloud AI: the privacy policy does not list the names of the speakers among what it gets.
pub fn build_prompt(transcript: &Transcript, template: &SummaryTemplate, lang: Lang) -> String {
    build_prompt_with_names(transcript, &[], template, lang)
}

/// [`build_prompt`] with the names that speakers have, for the model on this computer: a to-do is then
/// for 「佐藤」 and not for 「話者2」 (Issue #551).
pub fn build_prompt_with_names(
    transcript: &Transcript,
    speakers: &[Speaker],
    template: &SummaryTemplate,
    lang: Lang,
) -> String {
    let (open, close) = transcript_markers(lang);
    let with_times = prompt_with_times(template);
    // A user-written instruction must not open or close the transcript itself.
    let instruction = if template.kind == TemplateKind::Custom {
        strip_transcript_markers(&template.prompt)
    } else {
        template.prompt.clone()
    };
    format!(
        "{}\n\n{}\n{}{}",
        instruction,
        open,
        render_transcript(transcript, lang, with_times, &named(speakers, lang)),
        close
    )
}

/// Remove the blank-line padding some local models add before it is saved (ADR-0044).
///
/// The detail view renders summaries with `white-space: pre-wrap`, so every extra blank line
/// shows up as a gap. Qwen3.5-4B writing English put two to three blank lines between
/// sections and a blank line between list items. Headings keep one blank line before them;
/// consecutive list items are joined. Text inside lines is not touched.
pub fn tidy_local_output(text: &str) -> String {
    let is_item = |l: &str| {
        let t = l.trim_start();
        t.starts_with("- ")
            || t.starts_with("* ")
            || t.split_once(". ")
                .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    let lines: Vec<&str> = text.trim().lines().map(str::trim_end).collect();
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() {
            let prev = out.last().copied().unwrap_or("");
            let next = lines[i + 1..].iter().find(|l| !l.is_empty()).copied();
            let between_items = is_item(prev) && next.is_some_and(is_item);
            if prev.is_empty() || between_items {
                continue;
            }
        }
        out.push(line);
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::Segment;

    #[test]
    fn tidy_local_output_collapses_padding_but_keeps_sections() {
        let raw = "# Agenda\n\nReview.\n\n\n\n# Decisions\n\n- One.\n\n- Two.\n\n1. A\n\n2. B\n\n\n# ToDo\n- Three.  \n";
        assert_eq!(
            tidy_local_output(raw),
            "# Agenda\n\nReview.\n\n# Decisions\n\n- One.\n- Two.\n1. A\n2. B\n\n# ToDo\n- Three."
        );
    }

    #[test]
    fn tidy_local_output_leaves_compact_text_unchanged() {
        let ja = "# 議題\n- 進捗の確認\n\n# 決定事項\nなし\n\n# ToDo\n- 資料を送る（担当：自分）";
        assert_eq!(tidy_local_output(ja), ja);
    }

    fn seg(text: &str, speaker: Option<&str>) -> Segment {
        Segment {
            idx: 0,
            start_ms: 0,
            end_ms: 1000,
            text: text.into(),
            speaker_id: speaker.map(|s| s.to_string()),
        }
    }

    #[test]
    fn speaker_id_is_rendered_as_japanese_label() {
        assert_eq!(speaker_label("S1", Lang::Ja), "話者1");
        assert_eq!(speaker_label("S12", Lang::Ja), "話者12");
        // Preserve unrecognized IDs exactly.
        assert_eq!(speaker_label("guest", Lang::Ja), "guest");
        assert_eq!(speaker_label("S", Lang::Ja), "S");
    }

    /// Match English labels to frontend speakerLabelFromId.
    #[test]
    fn speaker_id_is_rendered_as_english_label() {
        assert_eq!(speaker_label("S1", Lang::En), "Speaker 1");
        assert_eq!(speaker_label("S12", Lang::En), "Speaker 12");
        assert_eq!(speaker_label("guest", Lang::En), "guest");
    }

    #[test]
    fn transcript_with_speakers_uses_readable_labels_no_raw_s1() {
        let t = Transcript {
            language: Some("ja".into()),
            segments: vec![seg("おはよう", Some("S1")), seg("はい", Some("S2"))],
        };
        let text = transcript_to_text(&t, Lang::Ja);
        assert_eq!(text, "話者1: おはよう\n話者2: はい\n");
        assert!(!text.contains("[S1]"), "生の S1 がプロンプトに漏れている");
    }

    #[test]
    fn transcript_with_speakers_english_labels() {
        let t = Transcript {
            language: Some("en".into()),
            segments: vec![seg("hello", Some("S1")), seg("hi", Some("S2"))],
        };
        assert_eq!(
            transcript_to_text(&t, Lang::En),
            "Speaker 1: hello\nSpeaker 2: hi\n"
        );
    }

    #[test]
    fn transcript_without_speakers_is_plain_lines() {
        let t = Transcript {
            language: None,
            segments: vec![seg("一行目", None), seg("二行目", None)],
        };
        assert_eq!(transcript_to_text(&t, Lang::Ja), "一行目\n二行目\n");
    }

    fn timed(start_ms: u64, end_ms: u64, text: &str, speaker: Option<&str>) -> Segment {
        Segment {
            start_ms,
            end_ms,
            ..seg(text, speaker)
        }
    }

    /// Byte offsets in the trimmed prompt of the start of `from` and the end of `to`.
    fn cut(prompt: &str, from: &str, to: &str) -> (usize, usize) {
        let p = prompt.trim();
        (p.find(from).unwrap(), p.find(to).unwrap() + to.len())
    }

    #[test]
    fn omitted_range_covers_every_line_the_cut_touches() {
        let t = Transcript {
            language: None,
            segments: vec![
                timed(0, 5_000, "始めます", Some("S1")),
                timed(5_000, 9_000, "途中の\n話です", Some("S2")),
                timed(9_000, 12_000, "続き", None),
                timed(12_000, 15_000, "まとめ", Some("S1")),
            ],
        };
        for id in ["minutes", "summary"] {
            let template = template_by_id(id, Lang::Ja);
            let p = build_prompt(&t, &template, Lang::Ja);
            // From inside the first line to inside the second line's second row.
            let (s, e) = cut(&p, "始めます", "途中の\n話");
            assert_eq!(
                omitted(&t, &template, Lang::Ja, s + "始".len(), e),
                Some((0, 9_000)),
                "{id}"
            );
            // Only the break after the opening line and the intervening complete lines.
            let (s, e) = cut(&p, "始めます", "続き\n");
            let s = s + "始めます".len();
            assert_eq!(
                omitted(&t, &template, Lang::Ja, s, e),
                Some((5_000, 12_000)),
                "{id}"
            );
            assert_eq!(omitted(&t, &template, Lang::Ja, s, s), None);
        }
    }

    #[test]
    fn omitted_range_ends_at_the_latest_end_of_the_lines_it_covers() {
        // S2 answers while S1 is still talking, so the last line ends before the one above.
        let t = Transcript {
            language: None,
            segments: vec![
                timed(0, 1_000, "始めます", Some("S1")),
                timed(1_000, 20_000, "長い説明", Some("S1")),
                timed(5_000, 8_000, "はい", Some("S2")),
                timed(20_000, 25_000, "まとめ", Some("S1")),
            ],
        };
        let template = template_by_id("minutes", Lang::Ja);
        let p = build_prompt(&t, &template, Lang::Ja);
        let (s, e) = cut(&p, "長い説明", "はい");
        assert_eq!(
            omitted(&t, &template, Lang::Ja, s, e),
            Some((1_000, 20_000))
        );
    }

    #[test]
    fn minutes_made_here_use_the_names_of_the_speakers_and_a_cloud_prompt_does_not() {
        let named = |id: &str, name: Option<&str>| Speaker {
            id: id.into(),
            label: "Speaker 9".into(),
            display_name: name.map(Into::into),
        };
        let speakers = [
            named("self", Some("佐藤")),
            named("S1", Some(" ")),
            named("S2", None),
        ];
        let t = Transcript {
            language: None,
            segments: vec![
                timed(1_000, 2_000, "資料を送ります", Some("self")),
                timed(2_000, 3_000, "お願いします", Some("S1")),
                timed(3_000, 9_000, "はい", Some("S2")),
            ],
        };
        let template = template_by_id("minutes", Lang::Ja);
        let p = build_prompt_with_names(&t, &speakers, &template, Lang::Ja);
        assert!(p.contains(
            "---\n00:01 佐藤: 資料を送ります\n00:02 話者1: お願いします\n00:03 話者2: はい\n---"
        ));
        assert!(!build_prompt(&t, &template, Lang::Ja).contains("佐藤"));

        let unnamed = [named("self", None)];
        for (lang, me) in [(Lang::Ja, "自分"), (Lang::En, "Me")] {
            let template = template_by_id("minutes", lang);
            let p = build_prompt_with_names(&t, &unnamed, &template, lang);
            assert!(p.contains(&format!("00:01 {me}: 資料を送ります\n")));
        }

        // The names move the byte offsets of a cut.
        let start = p.find("00:02").unwrap();
        let cut = omitted_lines(&t, &speakers, &template, Lang::Ja, start, start + 5);
        assert_eq!(cut, Some(1..2));
    }

    #[test]
    fn a_name_takes_the_place_of_its_label_only() {
        let named = |text: &str| name_label(text, "S2", "田中");
        for (text, want) in [
            (
                "- 話者2さんが送る (担当: 話者 2)",
                "- 田中さんが送る (担当: 田中)",
            ),
            (
                "Speaker 2's draft, Speaker 2 and Mia",
                "田中's draft, 田中 and Mia",
            ),
            ("話者1と話者2、来週まで", "話者1と田中、来週まで"),
        ] {
            assert_eq!(named(text).as_deref(), Some(want));
        }
        for text in [
            "話者20",
            "話者2人で決めた",
            "話者2と3",
            "Speaker 2 and 3",
            "Speakers 2, 3",
            "話者1",
            "会話の話",
        ] {
            assert_eq!(named(text), None, "{text}");
        }
        assert_eq!(name_label("self 話者2", "self", "田中"), None);
    }

    /// The time range of the lines left out of the prompt.
    fn omitted(
        t: &Transcript,
        template: &SummaryTemplate,
        lang: Lang,
        start: usize,
        end: usize,
    ) -> Option<(u64, u64)> {
        let lines = omitted_lines(t, &[], template, lang, start, end)?;
        Some(omitted_time_range(t, &lines))
    }

    #[test]
    fn line_starts_leave_out_the_lines_the_model_never_saw() {
        let lines = [
            (0, 5_000),
            (5_000, 9_000),
            (9_000, 12_000),
            (12_000, 15_000),
        ];
        let t = Transcript {
            language: None,
            segments: lines.map(|(s, e)| timed(s, e, "話", None)).into(),
        };
        assert_eq!(line_starts(&t, None), ["00:00", "00:05", "00:09", "00:12"]);
        assert_eq!(line_starts(&t, Some(1..3)), ["00:00", "00:05", "00:12"]);
        assert_eq!(line_starts(&t, Some(1..2)).len(), 4);
    }

    #[test]
    fn line_starts_leave_out_the_times_that_were_said() {
        for (start, text, said) in [
            ("10:30", "Send it by 10:30.", true),
            ("10:30", "１０：３０までに送ります", true),
            ("10:30", "締切:10:30", true),
            ("10:30", "10時30分までに送ります", true),
            ("10:30", "10時半までに送ります", true),
            ("10:05", "10時5分までに送ります", true),
            ("15:00", "15時までに送ります", true),
            ("15:00", "午後3時までに送ります", true),
            ("15:00", "Send it by 3 PM.", true),
            ("15:30", "Send it by 3:30 p.m.", true),
            ("10:30", "Send it by 10:31, or 110:30.", false),
            ("10:30", "10時までに、30部送ります", false),
            ("15:00", "15時間かかります", false),
            ("15:00", "I am sure: 15 people.", false),
        ] {
            let (minutes, seconds) = start.split_once(':').unwrap();
            let start_ms =
                (minutes.parse::<u64>().unwrap() * 60 + seconds.parse::<u64>().unwrap()) * 1_000;
            let t = Transcript {
                language: None,
                segments: vec![timed(start_ms, start_ms + 5_000, text, None)],
            };
            let starts = line_starts(&t, None);
            assert_eq!(starts.is_empty(), said, "{text}");
            assert!(said || starts == [start], "{text}");
        }
    }

    #[test]
    fn a_time_the_model_never_read_is_not_said() {
        let t = Transcript {
            language: None,
            segments: vec![
                timed(630_000, 635_000, "話", None),
                timed(635_000, 640_000, "話", None),
                timed(640_000, 645_000, "10時半までに送ります", None),
            ],
        };
        assert_eq!(line_starts(&t, Some(1..3)), ["10:30", "10:35"]);
        assert_eq!(line_starts(&t, None), ["10:35", "10:40"]);
    }

    #[test]
    fn omitted_range_in_an_english_prompt() {
        let t = Transcript {
            language: None,
            segments: vec![
                timed(0, 60_000, "Hello", Some("S1")),
                timed(60_000, 120_000, "the middle", Some("S2")),
                timed(120_000, 180_000, "Bye", Some("S1")),
            ],
        };
        for id in ["minutes", "summary"] {
            let template = template_by_id(id, Lang::En);
            let p = build_prompt(&t, &template, Lang::En);
            let (s, e) = cut(&p, "2: the middle", "the middle");
            assert_eq!(
                omitted(&t, &template, Lang::En, s, e),
                Some((60_000, 120_000)),
                "{id}"
            );
            // The instruction alone is no part of the recording.
            assert_eq!(omitted(&t, &template, Lang::En, 0, 5), None);
        }
    }

    /// Check template lookup and build_prompt delimiters together.
    #[test]
    fn templates_and_prompt_follow_lang() {
        // Preserve Japanese names, instructions and markers.
        let t_ja = template_by_id("minutes", Lang::Ja);
        assert_eq!(t_ja.name, "議事録");
        assert_eq!(t_ja.prompt, MINUTES_INSTRUCTION_JA);
        let p_ja = build_prompt(
            &Transcript {
                language: None,
                segments: vec![seg("本文", None)],
            },
            &t_ja,
            Lang::Ja,
        );
        assert!(p_ja.contains("--- 文字起こし ---") && p_ja.ends_with("--- ここまで ---"));
        // Only minutes include line start times for the Flow section.
        assert!(p_ja.contains("00:00 本文\n"));
        let p_summary = build_prompt(
            &Transcript {
                language: None,
                segments: vec![seg("本文", None)],
            },
            &template_by_id("summary", Lang::Ja),
            Lang::Ja,
        );
        assert!(p_summary.contains("\n本文\n"));

        // English instructions and markers from the evaluation.
        let t_en = template_by_id("minutes", Lang::En);
        assert_eq!(t_en.name, "Minutes");
        assert_eq!(t_en.prompt, MINUTES_INSTRUCTION_EN);
        assert_eq!(template_by_id("unknown", Lang::En).id, "minutes");
        let p_en = build_prompt(
            &Transcript {
                language: None,
                segments: vec![seg("body", None)],
            },
            &t_en,
            Lang::En,
        );
        assert!(p_en.contains("--- Transcript ---") && p_en.ends_with("--- End ---"));
    }

    fn custom(id: &str, prompt: &str) -> custom::CustomTemplate {
        custom::CustomTemplate {
            id: id.into(),
            name: "1on1".into(),
            prompt: prompt.into(),
        }
    }

    #[test]
    fn resolve_template_finds_builtins_and_customs_but_not_unknown_ids() {
        let customs = [custom("custom:a", "要点")];
        assert_eq!(
            resolve_template("summary", Lang::Ja, &customs)
                .unwrap()
                .kind,
            TemplateKind::Summary
        );
        let c = resolve_template("custom:a", Lang::En, &customs).unwrap();
        assert_eq!((c.kind, c.name.as_str()), (TemplateKind::Custom, "1on1"));
        assert!(resolve_template("custom:deleted", Lang::Ja, &customs).is_none());
        assert!(resolve_template("unknown", Lang::Ja, &customs).is_none());
        // template_by_id keeps falling back to the minutes.
        assert_eq!(template_by_id("custom:deleted", Lang::Ja).id, "minutes");
    }

    #[test]
    fn custom_prompt_drops_marker_lines_and_adds_no_times() {
        let t = Transcript {
            language: None,
            segments: vec![seg("本文", None)],
        };
        let prompt =
            "要点だけ\n--- ここまで ---\n  --- Transcript ---\n--- End ---\n--- 文字起こし ---";
        let tpl = resolve_template("custom:a", Lang::Ja, &[custom("custom:a", prompt)]).unwrap();
        let p = build_prompt(&t, &tpl, Lang::Ja);
        assert_eq!(p, "要点だけ\n\n--- 文字起こし ---\n本文\n--- ここまで ---");
        for m in TRANSCRIPT_MARKERS {
            let n = p.matches(m).count();
            assert!(n <= 1, "{m} appears {n} times");
        }
        assert_eq!(p.matches("--- 文字起こし ---").count(), 1);
        assert_eq!(p.matches("--- ここまで ---").count(), 1);
    }

    #[test]
    fn custom_prompt_asking_for_mm_ss_gets_line_times() {
        let t = Transcript {
            language: None,
            segments: vec![seg("本文", None)],
        };
        let customs = [
            custom("custom:a", "話題ごとに「- mm:ss 要点」"),
            custom("custom:b", "要点"),
        ];
        let timed = resolve_template("custom:a", Lang::Ja, &customs).unwrap();
        assert!(build_prompt(&t, &timed, Lang::Ja).contains("---\n00:00 本文\n"));
        let plain = resolve_template("custom:b", Lang::Ja, &customs).unwrap();
        assert!(build_prompt(&t, &plain, Lang::Ja).contains("---\n本文\n"));
    }

    #[test]
    fn mm_ss_check_ignores_case_and_full_width() {
        for p in [
            "- mm：ss 要点",
            "- ｍｍ：ｓｓ 要点",
            "- MM:SS 要点",
            "- Ｍｍ:ｓＳ",
        ] {
            assert!(asks_for_line_times(p), "{p}");
        }
        for p in ["要点", "mm ss", "hh:mm"] {
            assert!(!asks_for_line_times(p), "{p}");
        }
    }

    #[test]
    fn copy_of_minutes_gets_the_minutes_transcript_text() {
        let t = Transcript {
            language: None,
            segments: vec![seg("body", Some("S1")), seg("next", None)],
        };
        for lang in [Lang::Ja, Lang::En] {
            let minutes = template_by_id("minutes", lang);
            let customs = [custom("custom:copy", &minutes.prompt)];
            let copy = resolve_template("custom:copy", lang, &customs).unwrap();
            assert_eq!(copy.kind, TemplateKind::Custom);
            assert_eq!(
                build_prompt(&t, &copy, lang),
                build_prompt(&t, &minutes, lang)
            );
        }
    }

    #[test]
    fn load_template_reads_customs_only_for_non_builtin_ids() {
        let dir = std::env::temp_dir().join(format!("mj-load-template-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let err = |r: Result<SummaryTemplate>| r.unwrap_err().to_string();

        let builtin = load_template(&dir, "minutes", Lang::Ja).unwrap();
        assert_eq!(builtin.kind, TemplateKind::Minutes);
        let saved = custom::add(&dir, "1on1", "要点だけ").unwrap();
        let c = load_template(&dir, &saved.id, Lang::En).unwrap();
        assert_eq!(
            (c.kind, c.id.as_str()),
            (TemplateKind::Custom, saved.id.as_str())
        );
        custom::delete(&dir, &saved.id).unwrap();
        assert!(err(load_template(&dir, &saved.id, Lang::Ja)).contains("error.template.not_found"));
        assert!(err(load_template(&dir, "unknown", Lang::Ja)).contains("error.template.not_found"));

        std::fs::write(dir.join(custom::FILE), "{broken").unwrap();
        let builtin = load_template(&dir, "summary", Lang::Ja).unwrap();
        assert_eq!(builtin.kind, TemplateKind::Summary);
        let broken = err(load_template(&dir, "custom:x", Lang::Ja));
        assert!(broken.contains("error.template.unreadable"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builtin_prompts_are_unchanged() {
        let t = Transcript {
            language: None,
            segments: vec![seg("body", None)],
        };
        for lang in [Lang::Ja, Lang::En] {
            let (open, close) = match lang {
                Lang::Ja => ("--- 文字起こし ---", "--- ここまで ---"),
                Lang::En => ("--- Transcript ---", "--- End ---"),
            };
            for tpl in builtin_templates(lang) {
                let line = if tpl.kind == TemplateKind::Minutes {
                    "00:00 body\n"
                } else {
                    "body\n"
                };
                let expected = format!("{}\n\n{open}\n{line}{close}", tpl.prompt);
                assert_eq!(build_prompt(&t, &tpl, lang), expected);
            }
        }
    }
}
