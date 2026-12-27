//! Parse the three sections shown in the detail view (Issue #222)
//! (en: Decisions / To-dos / Flow).
//!
//! The content is saved as the model wrote it, so exports, search and MCP read the same text. Only the
//! action item template loses its empty owner and due fields, and the to-dos of the minutes lose a due
//! time copied from the start of a transcript line (Issues #495, #506). The to-dos are also saved as `action_items` (text, assignee, due), which the detail view
//! shows as checkbox rows. Minutes saved before this change have other headings and no
//! action items, and still render as Markdown.

use super::names::is_numbered_speaker;
use crate::lang::Lang;
use crate::schemas::{ActionItem, Speaker, Summary, SummaryTemplate, TemplateKind};

/// `mm:ss` from milliseconds. Past an hour the minutes keep counting (`75:04`), so every
/// time in the flow has the same shape and the player can seek to it.
pub fn format_clock(ms: u64) -> String {
    let total = ms / 1000;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// Put a note in front of a summary that leaves out `start_ms..end_ms` of a long recording
/// ([`super::omitted_time_range`]), followed by an empty line. `lang` is the summary's.
pub fn with_omission_note(summary: &str, (start_ms, end_ms): (u64, u64), lang: Lang) -> String {
    let (start, end) = (format_clock(start_ms), format_clock(end_ms));
    let note = match lang {
        Lang::Ja => format!("※ 録音が長いため、{start}〜{end} の内容は含まれていません。"),
        Lang::En => format!("Note: this recording is long, so {start}-{end} is not covered."),
    };
    format!("{note}\n\n{summary}")
}

/// Wrap a model's output in a [`Summary`]: for the minutes, also pick out the to-dos.
/// A custom template, even a copy of the minutes, gets no action items by decision
/// (Issue #318): its to-dos stay in the text of the summary, so nothing is lost.
/// `line_starts` are the start times of the transcript lines as the prompt writes them
/// ([`format_clock`]); a to-do's due time copied from one of them goes (Issue #506).
pub fn finish_summary(
    template: &SummaryTemplate,
    content: String,
    line_starts: &[String],
) -> Summary {
    finish_summary_with_names(template, content, line_starts, &[])
}

/// [`finish_summary`] for a prompt with the names of these speakers.
pub fn finish_summary_with_names(
    template: &SummaryTemplate,
    content: String,
    line_starts: &[String],
    speakers: &[Speaker],
) -> Summary {
    let content = match template.kind {
        TemplateKind::ActionItems => {
            let lines: Vec<String> = content
                .lines()
                .map(|line| without_unknown_details(line, None))
                .collect();
            lines.join("\n")
        }
        TemplateKind::Minutes => {
            let starts: Vec<u64> = line_starts.iter().filter_map(|t| seconds(t)).collect();
            todos_without_unknown_details(&content, Some((&starts, speakers)))
        }
        TemplateKind::Summary | TemplateKind::Custom => content,
    };
    let action_items = if template.kind == TemplateKind::Minutes {
        parse_action_items(&content)
    } else {
        Vec::new()
    };
    Summary {
        template_id: template.id.clone(),
        content,
        action_items,
        stale: false,
    }
}

const TODO_HEADINGS: &[&str] = &["やること", "to-dos", "to-do", "todos", "todo", "to do"];
/// Accept the older Japanese heading used before Issue #222.
const DECISION_HEADINGS: &[&str] = &["決まったこと", "決定事項", "decisions", "decision"];
const NOTHING: &[&str] = &[
    "なし",
    "特になし",
    "やることなし",
    "none",
    "no decisions",
    "no decisions were made",
    "no to-dos",
    "n/a",
    "-",
];
/// What the models write for an owner or a due date that nobody named, and the placeholders of the
/// format and the example in the prompts. The field stays empty.
const UNKNOWN: &[&str] = &[
    "tbd",
    "unknown",
    "not specified",
    "not mentioned",
    "未定",
    "不明",
    "name",
    "date",
    "名前",
    "期限",
    "○○",
    "○月○日",
];
pub(super) const OWNER_KEYS: &[&str] = &["担当", "担当者", "owner", "assignee"];
pub(super) const DUE_KEYS: &[&str] = &["期限", "due", "due date", "deadline"];

/// Return heading text from lines like # To-dos, ## To-dos: or **To-dos**, or None.
fn heading(line: &str) -> Option<String> {
    let t = line.trim();
    let text = match t.strip_prefix('#') {
        Some(rest) => rest.trim_start_matches('#').trim(),
        None => t.strip_prefix("**")?.strip_suffix("**")?.trim(),
    };
    let text = text.trim_matches('*').trim();
    Some(text.trim_end_matches([':', '：']).trim().to_lowercase())
}

/// The text of a list item, without its marker (`- `, `* `, `・`, `1. `, `- [ ] `).
fn list_item(line: &str) -> Option<&str> {
    let t = line.trim();
    let rest = if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        r
    } else if let Some(r) = t.strip_prefix('・') {
        r
    } else {
        let (n, r) = t.split_once(". ")?;
        if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        r
    };
    let rest = rest
        .strip_prefix("[ ] ")
        .or_else(|| rest.strip_prefix("[x] "))
        .unwrap_or(rest);
    Some(rest.trim())
}

/// The `key: value` fields inside an item's trailing parenthesis, keyed by an owner/due key
/// in any case. A field starts only where a separator (or the start) is followed by a known
/// key and a colon. Preserve punctuation within values, so a numeric date keeps its slash and
/// `due: December 25, 2026` keeps the year. A nested bracket belongs to the value around it.
/// The first value is what stands before the first field.
fn detail_fields(inner: &str, open: char, close: char) -> (&str, Vec<(&str, &str)>) {
    const SEPARATORS: &[char] = &['、', ',', '，', ';', '；', '/'];
    // (byte offset where the field's key starts, key, byte offset of its value)
    let mut starts: Vec<(usize, &str, usize)> = Vec::new();
    let mut at_field_start = true;
    let mut depth = 0usize;
    for (i, c) in inner.char_indices() {
        if at_field_start && !c.is_whitespace() {
            let rest = &inner[i..];
            if let Some(colon) = rest.find([':', '：']) {
                let key = rest[..colon].trim();
                if is_key(OWNER_KEYS, key) || is_key(DUE_KEYS, key) {
                    let colon_len = rest[colon..].chars().next().map_or(1, char::len_utf8);
                    starts.push((i, key, i + colon + colon_len));
                }
            }
            at_field_start = false;
        }
        if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && SEPARATORS.contains(&c) {
            at_field_start = true;
        }
    }
    let mut fields = Vec::with_capacity(starts.len());
    for (n, (_, key, value_start)) in starts.iter().enumerate() {
        let end = match starts.get(n + 1) {
            // Stop at the separator before the next field.
            Some((next, _, _)) => inner[..*next]
                .trim_end()
                .char_indices()
                .last()
                .filter(|(_, c)| SEPARATORS.contains(c))
                .map_or(*next, |(j, _)| j),
            None => inner.len(),
        };
        let value = if *value_start <= end {
            &inner[*value_start..end]
        } else {
            ""
        };
        fields.push((*key, value));
    }
    let lead = &inner[..starts.first().map_or(inner.len(), |(start, _, _)| *start)];
    let lead = lead.trim_matches(|c: char| c.is_whitespace() || SEPARATORS.contains(&c));
    (lead, fields)
}

fn is_key(keys: &[&str], key: &str) -> bool {
    keys.contains(&key.to_lowercase().as_str())
}

/// The words of an item or a field in lower case, without `**`, a final period and spaces.
fn bare_words(text: &str) -> String {
    text.trim_matches(|c: char| matches!(c, '*' | '.' | '。') || c.is_whitespace())
        .to_lowercase()
}

/// Whether an item only says that there is nothing to list, also as `**None**` or `No to-dos.`.
fn is_nothing(item: &str) -> bool {
    NOTHING.contains(&bare_words(item).as_str())
}

/// The value of an owner or due field, or None when it only says that nobody named one.
pub(crate) fn known_value(value: &str) -> Option<&str> {
    let value = value.trim();
    let unknown =
        value.is_empty() || is_nothing(value) || UNKNOWN.contains(&bare_words(value).as_str());
    (!unknown).then_some(value)
}

/// The numbers of `mm:ss` (minutes may pass 60) or `h:mm:ss`, also in full-width digits and colons.
fn clock_parts(time: &str) -> Option<Vec<u64>> {
    let time: String = time
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '：' => ':',
            c => c,
        })
        .collect();
    let parts: Vec<&str> = time.split(':').collect();
    let digits = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if !(2..=3).contains(&parts.len()) || !parts.iter().all(digits) || parts[0].len() > 3 {
        return None;
    }
    if parts[1..].iter().any(|p| p.len() != 2) {
        return None;
    }
    parts.iter().map(|p| p.parse().ok()).collect()
}

/// A [`clock_parts`] time in seconds, so `0:35` and `00:35` are the same.
fn seconds(time: &str) -> Option<u64> {
    Some(clock_parts(time)?.iter().fold(0, |total, p| total * 60 + p))
}

/// The clock times in a line of the transcript, as [`seconds`]: `10:30`, `3 pm`, 「10時半」, 「10時5分」.
/// A time before noon also counts as the one 12 hours later: the model writes 「午後3時」 as `15:00`.
pub(super) fn said_times(text: &str) -> Vec<u64> {
    // `15:` is the full hour.
    const HOURS: &[(&str, &str)] = &[
        ("：", ":"),
        ("時間", " "),
        ("時半", ":30 "),
        ("時", ":"),
        (" p.m", ":"),
        (" pm", ":"),
        ("pm", ":"),
        (" a.m", ":"),
        (" am", ":"),
        ("am", ":"),
    ];
    let text = HOURS.iter().fold(text.to_lowercase(), |text, (from, to)| {
        text.replace(from, to)
    });
    let is_part = |c: char| matches!(c, '0'..='9' | '０'..='９' | ':');
    let mut times = Vec::new();
    for time in text.split(|c| !is_part(c)) {
        let parts: Vec<&str> = time.trim_matches(':').split(':').collect();
        let clock = match parts[..] {
            [hour] if time.ends_with(':') => format!("{hour}:00"),
            [hour, minute] => format!("{hour}:{minute:0>2}"),
            _ => continue,
        };
        if let Some(time) = seconds(&clock) {
            times.push(time);
            if time < 12 * 60 {
                times.push(time + 12 * 60);
            }
        }
    }
    times
}

/// Whether a due value is only times copied from the transcript: clock times, brackets and range
/// marks, and each time the start of a line, `00:00` or one no clock shows, such as `41:20`
/// (`24:00` ends a day). `Friday 10:18` and `10:18 today` stay (Issue #506).
fn is_copied_time(value: &str, line_starts: &[u64]) -> bool {
    const MARKS: &[char] = &[
        '[', ']', '(', ')', '（', '）', '【', '】', '［', '］', '~', '〜', '～', '-', '－', '–',
        '—',
    ];
    let value = bare_words(value).replace(MARKS, " ");
    let mut times = value.split_whitespace().peekable();
    times.peek().is_some()
        && times.all(|time| {
            let Some(parts) = clock_parts(time) else {
                return false;
            };
            let (hour, rest) = (parts[0], &parts[1..]);
            let no_clock = parts.iter().all(|&p| p == 0)
                || rest.iter().any(|&p| p > 59)
                || hour > 24
                || (hour == 24 && rest.iter().any(|&p| p > 0));
            no_clock || seconds(time).is_some_and(|secs| line_starts.contains(&secs))
        })
}

/// The parenthesis with owner and due fields at the end of an item.
struct Parenthesis<'a> {
    start: usize,
    open: char,
    close: char,
    inner: &'a str,
    /// What closes the text around it, as the last bracket of `(see the ticket (due: Friday))`.
    tail: &'a str,
}

/// Of the brackets that close at the end, the outermost one with owner and due fields of its own:
/// the inner one in `(see the ticket (due: Friday))`, the outer one in `(owner: Sam (due: Friday))`.
/// A closing bracket without an opening one is left out, as the last one in
/// `(owner: Sam, due: Friday))`.
fn trailing_parenthesis(item: &str) -> Option<Parenthesis<'_>> {
    let (open, close) = if item.ends_with('）') {
        ('（', '）')
    } else if item.ends_with(')') {
        ('(', ')')
    } else {
        return None;
    };
    let end = item.trim_end_matches(close).len();
    let closing = &item[end..];
    // The brackets still open before the closing ones, the innermost last.
    let mut opened = Vec::new();
    for (at, c) in item[..end].char_indices() {
        if c == open {
            opened.push(at);
        } else if c == close {
            opened.pop();
        }
    }
    let count = closing.chars().count().min(opened.len());
    let width = close.len_utf8();
    // `n` closing brackets stand before the one of this parenthesis.
    let nth = |n: usize| {
        let start = opened[opened.len() - 1 - n];
        Parenthesis {
            start,
            open,
            close,
            inner: &item[start + open.len_utf8()..end + n * width],
            tail: &closing[(n + 1) * width..count * width],
        }
    };
    let has_fields = |p: &Parenthesis| !detail_fields(p.inner, open, close).1.is_empty();
    let mut found = (0..count).rev().map(nth).find(has_fields)?;
    // `((due: Friday))` must not leave an empty pair.
    while !found.tail.is_empty() && item[..found.start].ends_with(open) {
        found.start -= open.len_utf8();
        found.tail = &found.tail[width..];
    }
    Some(found)
}

/// An item without its fields, and the fields. `None` when it has none.
fn split_fields(item: &str) -> Option<(String, Vec<(&str, String)>)> {
    let Parenthesis {
        start,
        open,
        close,
        inner,
        tail,
    } = trailing_parenthesis(item)?;
    let (lead, fields) = detail_fields(inner, open, close);
    let mut text = item[..start].trim().to_string();
    if !lead.is_empty() {
        // The model named the owner in its own way: `(Leo: Speaker 3, due: May 6)`. Keep it readable.
        let space = if open == '(' { " " } else { "" };
        text = format!("{text}{space}{open}{lead}{close}");
    }
    text.push_str(tail);
    Some((text, with_nested(fields)))
}

/// The fields and those in a bracket at the end of a value: `owner: Sam (due: Friday)` has two.
fn with_nested<'a>(fields: Vec<(&'a str, &'a str)>) -> Vec<(&'a str, String)> {
    let mut all = Vec::new();
    for (key, value) in fields {
        let value = value.trim();
        let (value, nested) = split_fields(value).unwrap_or((value.to_string(), Vec::new()));
        all.push((key, value));
        all.extend(nested);
    }
    all
}

/// The minutes with [`without_unknown_details`] for the items under the to-do heading, because copied
/// and exported minutes are this text. Every other line stays as the model wrote it.
pub(crate) fn todos_without_unknown_details(content: &str, prompt: Option<PromptLines>) -> String {
    let mut inside = false;
    let lines: Vec<String> = content
        .lines()
        .map(|line| {
            if let Some(h) = heading(line) {
                inside = TODO_HEADINGS.contains(&h.as_str());
            } else if inside && list_item(line).is_some() {
                return without_unknown_details(line, prompt);
            }
            line.to_string()
        })
        .collect();
    lines.join("\n")
}

/// The starts of the transcript lines in the prompt, and the speakers it named.
type PromptLines<'a> = (&'a [u64], &'a [Speaker]);

/// Of a long meeting the models write `(Speaker 1: 54:00)`, the speaker and the time of a line of the
/// transcript, and not `(owner: Speaker 1)`. A word that is no speaker stays: `(Duration: 45:00)`.
fn owner_before_time(line: &str, (line_starts, speakers): PromptLines) -> Option<String> {
    let (open, close) = if line.ends_with('）') {
        ('（', '）')
    } else {
        ('(', ')')
    };
    let (text, inner) = line.strip_suffix(close)?.rsplit_once(open)?;
    let (name, time) = inner.split_once([':', '：'])?;
    let name = name.trim_matches(|c: char| c == '*' || c.is_whitespace());
    // A bracket after the time closes one before this parenthesis.
    if time.ends_with(close) || !is_copied_time(time, line_starts) {
        return None;
    }
    let mut names = speakers.iter().filter_map(|s| s.display_name.as_deref());
    if !is_numbered_speaker(name) && !names.any(|n| n.trim() == name) {
        return None;
    }
    let japanese = |c: char| ('ぁ'..='ヿ').contains(&c) || ('一'..='鿿').contains(&c);
    let owner = if text.contains(japanese) {
        "担当"
    } else {
        "owner"
    };
    Some(format!("{text}{open}{owner}: {name}{close}"))
}

/// A line without the owner and due fields that name nobody and no date: 「（担当: 未定、期限: 5月）」
/// becomes 「（期限: 5月）」. With the lines of the `prompt`, a due time copied from the transcript goes too.
fn without_unknown_details(line: &str, prompt: Option<PromptLines>) -> String {
    let Some(Parenthesis {
        start,
        open,
        close,
        inner,
        tail,
    }) = trailing_parenthesis(line.trim_end())
    else {
        return prompt
            .and_then(|prompt| owner_before_time(line.trim_end(), prompt))
            .unwrap_or_else(|| line.to_string());
    };
    let (lead, fields) = detail_fields(inner, open, close);
    let fields = with_nested(fields);
    let kept = |key: &str, value: &str| -> Option<String> {
        let value = known_value(value)?;
        let copied = prompt
            .is_some_and(|(starts, _)| is_key(DUE_KEYS, key) && is_copied_time(value, starts));
        (!copied).then(|| value.to_string())
    };
    if fields.iter().all(|(key, value)| kept(key, value).is_some()) {
        return line.to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    if !lead.is_empty() {
        parts.push(lead.to_string());
    }
    for (key, value) in fields {
        parts.extend(kept(key, &value).map(|value| format!("{key}: {value}")));
    }
    if parts.is_empty() {
        return format!("{}{tail}", line[..start].trim_end());
    }
    let parts = parts.join(if open == '(' { ", " } else { "、" });
    format!("{}{open}{parts}{close}{tail}", &line[..start])
}

/// Split trailing owner and due fields such as (owner: Sam, due: Friday) from an item.
pub(super) fn split_details(item: &str) -> (String, Option<String>, Option<String>) {
    let Some((text, fields)) = split_fields(item) else {
        return (item.to_string(), None, None);
    };
    let (mut assignee, mut due) = (None, None);
    for (key, value) in fields {
        let Some(value) = known_value(&value) else {
            continue;
        };
        if is_key(OWNER_KEYS, key) {
            assignee = Some(value.to_string());
        } else {
            due = Some(value.to_string());
        }
    }
    (text, assignee, due)
}

/// Read Decisions in order, including the older Japanese heading (Issue #417). Return an empty list
/// when absent or explicitly empty.
pub fn parse_decisions(content: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut inside = false;
    for line in content.lines() {
        if let Some(h) = heading(line) {
            inside = DECISION_HEADINGS.contains(&h.as_str());
        } else if let Some(item) = list_item(line).filter(|i| inside && !i.is_empty()) {
            if !is_nothing(item) {
                items.push(item.to_string());
            }
        }
    }
    items
}

/// Read To-dos in order. Return an empty list when absent or explicitly empty.
pub fn parse_action_items(content: &str) -> Vec<ActionItem> {
    let mut items = Vec::new();
    let mut inside = false;
    for line in content.lines() {
        if let Some(h) = heading(line) {
            inside = TODO_HEADINGS.contains(&h.as_str());
            continue;
        }
        if !inside {
            continue;
        }
        let Some(item) = list_item(line) else {
            continue;
        };
        if item.is_empty() || is_nothing(item) {
            continue;
        }
        let (text, assignee, due) = split_details(item);
        if text.is_empty() {
            continue;
        }
        items.push(ActionItem {
            text,
            assignee,
            due,
            done: false,
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::summarize::template_by_id;

    fn item(text: &str, assignee: Option<&str>, due: Option<&str>) -> ActionItem {
        ActionItem {
            text: text.into(),
            assignee: assignee.map(Into::into),
            due: due.map(Into::into),
            done: false,
        }
    }

    #[test]
    fn an_owner_or_a_due_date_that_nobody_named_stays_empty() {
        let minutes = "# To-dos\n- Write the notes (owner: Sam, due: TBD)\n- 機材を確認する（担当: 未定、期限: なし）\n- Ask (owner: N/A)\n- Call (owner: NAME, due: DATE)\n- Print (owner: Not mentioned., due: **TBD**)\n- 送る（担当: ○○、期限: ○月○日）";
        assert_eq!(
            parse_action_items(minutes),
            vec![
                item("Write the notes", Some("Sam"), None),
                item("機材を確認する", None, None),
                item("Ask", None, None),
                item("Call", None, None),
                item("Print", None, None),
                item("送る", None, None),
            ]
        );
    }

    #[test]
    fn other_words_before_the_due_date_stay_in_the_text() {
        let minutes = "# To-dos\n- Set up redirects (Leo: Speaker 3, due: May 6)\n- 会場を予約する（話者2：田中、期限：今日中）\n- Send it (Sam, owner: Kim)\n- Fix it (see the ticket (due: Friday))\n- Call (owner: Sam, due: Friday))\n- Ask (owner: Sam (Sales), due: Friday))\n- Fix it (see the ticket (due: Friday)))\n- Fix it (see the ticket, by mail (Leo, due: Friday))\n- 送る（担当: 佐藤（期限: 金曜））\n- Send it (owner: Sam (Sales, due: Friday))\n- 頼む（担当: 未定（期限: 金曜））\n- 見る（（期限: 金曜））\n- Read it (see the ticket))";
        assert_eq!(
            parse_action_items(minutes),
            vec![
                item("Set up redirects (Leo: Speaker 3)", None, Some("May 6")),
                item("会場を予約する（話者2：田中）", None, Some("今日中")),
                item("Send it (Sam)", Some("Kim"), None),
                item("Fix it (see the ticket)", None, Some("Friday")),
                item("Call", Some("Sam"), Some("Friday")),
                item("Ask", Some("Sam (Sales)"), Some("Friday")),
                item("Fix it (see the ticket)", None, Some("Friday")),
                item(
                    "Fix it (see the ticket, by mail (Leo))",
                    None,
                    Some("Friday")
                ),
                item("送る", Some("佐藤"), Some("金曜")),
                item("Send it", Some("Sam (Sales)"), Some("Friday")),
                item("頼む", None, Some("金曜")),
                item("見る", None, Some("金曜")),
                item("Read it (see the ticket))", None, None),
            ]
        );
    }

    #[test]
    fn clock_is_minutes_and_seconds() {
        assert_eq!(format_clock(0), "00:00");
        assert_eq!(format_clock(14_999), "00:14");
        assert_eq!(format_clock(21 * 60_000 + 5_000), "21:05");
        assert_eq!(format_clock(75 * 60_000 + 4_000), "75:04");
    }

    #[test]
    fn japanese_todos_become_action_items() {
        let minutes = "# 決まったこと\n- ベータ版は金曜に出す\n\n# やること\n- リリースチェックリストを実施する（担当: 話者1、期限: 12月11日）\n- 告知文を下書きする（担当：佐藤）\n- インストーラの署名を確認する\n\n# 話の流れ\n- 00:00 リリース計画の確認\n- 00:14 告知の担当を決めた";
        assert_eq!(
            parse_action_items(minutes),
            vec![
                item(
                    "リリースチェックリストを実施する",
                    Some("話者1"),
                    Some("12月11日")
                ),
                item("告知文を下書きする", Some("佐藤"), None),
                item("インストーラの署名を確認する", None, None),
            ]
        );
    }

    #[test]
    fn english_todos_become_action_items() {
        let minutes = "## Decisions\n- Ship on Friday\n\n## To-dos:\n1. Run the release checklist (owner: Sam, due: Thursday)\n2. Draft the notice (due: Wednesday)\n- Check the signing (see the ticket)\n\n## Flow\n- 00:00 Release plan";
        assert_eq!(
            parse_action_items(minutes),
            vec![
                item("Run the release checklist", Some("Sam"), Some("Thursday")),
                item("Draft the notice", None, Some("Wednesday")),
                // A parenthesis without owner/due stays part of the text.
                item("Check the signing (see the ticket)", None, None),
            ]
        );
    }

    #[test]
    fn punctuation_inside_a_value_is_kept() {
        let minutes = "# やること\n- 資料を送る（担当: 田中、期限: 12/25）\n- Book the room (owner: Sam, due: December 25, 2026)\n- Fix the build (due: 1/5; owner: Kim, Lee)";
        assert_eq!(
            parse_action_items(minutes),
            vec![
                item("資料を送る", Some("田中"), Some("12/25")),
                item("Book the room", Some("Sam"), Some("December 25, 2026")),
                item("Fix the build", Some("Kim, Lee"), Some("1/5")),
            ]
        );
    }

    #[test]
    fn nothing_to_do_and_old_minutes_give_no_items() {
        assert!(parse_action_items(
            "# 決まったこと\nなし\n\n# やること\nなし\n\n# 話の流れ\n- 00:00 雑談"
        )
        .is_empty());
        assert!(parse_action_items("**To-dos**\n- None").is_empty());
        for nothing in [
            "No to-dos",
            "- No to-dos",
            "- No to-dos.",
            "- **None**",
            "- やることなし。",
        ] {
            let minutes = format!("# To-dos\n{nothing}\n\n# Flow\n- 00:00 Chat");
            assert!(parse_action_items(&minutes).is_empty(), "{nothing}");
        }
        // Keep legacy minutes from before Issue #222 unchanged
        // except for their ToDo list, which has the same meaning.
        assert!(parse_action_items("# 議題\n- 進捗\n\n# 決定事項\n- 出す").is_empty());
    }

    #[test]
    fn decisions_come_from_their_heading_only() {
        let minutes = "# 決まったこと\n- ベータ版は金曜に出す\n・告知は来週\n\n# やること\n- 資料を送る\n\n# 話の流れ\n- 00:00 計画";
        assert_eq!(
            parse_decisions(minutes),
            ["ベータ版は金曜に出す", "告知は来週"]
        );
        let en = "## Decisions:\n1. Ship on Friday\n\n## To-dos\n- Draft";
        assert_eq!(parse_decisions(en), ["Ship on Friday"]);
        let old = "# 議題\n- 進捗\n\n# 決定事項\n- 出す";
        assert_eq!(parse_decisions(old), ["出す"]);
        assert!(parse_decisions("# 決まったこと\nなし\n- なし\n\n# やること\n- 送る").is_empty());
        assert!(parse_decisions("**Decisions**\n- None").is_empty());
        for nothing in [
            "No decisions",
            "- No decisions",
            "- No decisions.",
            "- No decisions were made.",
        ] {
            let minutes = format!("# Decisions\n{nothing}\n\n# To-dos\n- Send it");
            assert!(parse_decisions(&minutes).is_empty(), "{nothing}");
        }
    }

    #[test]
    fn finish_summary_parses_only_the_minutes() {
        let text = "# やること\n- 資料を送る（担当: 自分）".to_string();
        let minutes = finish_summary(&template_by_id("minutes", Lang::Ja), text.clone(), &[]);
        assert_eq!(minutes.content, text);
        assert_eq!(
            minutes.action_items,
            vec![item("資料を送る", Some("自分"), None)]
        );
        let summary = finish_summary(&template_by_id("summary", Lang::Ja), text, &[]);
        assert!(summary.action_items.is_empty());
    }

    #[test]
    fn the_text_of_the_minutes_has_no_unknown_owners_either() {
        let text = "# 決まったこと\n- 新しい案で進める（担当: 未定）\n\n# やること\n- 資料を送る（担当: 不明、期限: 未定）\n- 部屋を取る（担当: 佐藤、期限: 未定）";
        let minutes = finish_summary(&template_by_id("minutes", Lang::Ja), text.into(), &[]);
        assert_eq!(
            minutes.content,
            "# 決まったこと\n- 新しい案で進める（担当: 未定）\n\n# やること\n- 資料を送る\n- 部屋を取る（担当: 佐藤）"
        );
        assert_eq!(
            minutes.action_items,
            vec![
                item("資料を送る", None, None),
                item("部屋を取る", Some("佐藤"), None)
            ]
        );
    }

    #[test]
    fn action_items_lose_owner_and_due_fields_that_name_nothing() {
        for (written, kept) in [
            ("- 資料を送る（担当: ○○、期限: 未定）", "- 資料を送る"),
            ("- 資料を送る（担当: 名前、期限: 期限）", "- 資料を送る"),
            (
                "- 資料を送る（担当：不明、期限：5月1日）",
                "- 資料を送る（期限: 5月1日）",
            ),
            ("* Send it (Owner: Sam, due: N/A)", "* Send it (Owner: Sam)"),
            (
                "- Send it (Leo, owner: TBD, due: May 6)",
                "- Send it (Leo, due: May 6)",
            ),
            (
                "- 水を買う（担当：佐藤）\n  - 冷やす（任意）",
                "- 水を買う（担当：佐藤）\n  - 冷やす（任意）",
            ),
            (
                "- Send it (owner: Sam (Sales), due: TBD)",
                "- Send it (owner: Sam (Sales))",
            ),
            // A parenthesis in another one, and one closing bracket too many.
            (
                "- Send it (owner: Sam, due: TBD))",
                "- Send it (owner: Sam)",
            ),
            (
                "- Fix it (see the ticket (owner: Sam, due: TBD))",
                "- Fix it (see the ticket (owner: Sam))",
            ),
            (
                "- 直す（チケット参照（期限: 未定））",
                "- 直す（チケット参照）",
            ),
            (
                "- Fix it (see the ticket (due: TBD)))",
                "- Fix it (see the ticket)",
            ),
            ("- Send it ((due: TBD))", "- Send it"),
            ("- Send it (later))", "- Send it (later))"),
            ("なし", "なし"),
        ] {
            let list = finish_summary(
                &template_by_id("action_items", Lang::Ja),
                written.into(),
                &[],
            );
            assert_eq!(list.content, kept);
            let summary = finish_summary(&template_by_id("summary", Lang::Ja), written.into(), &[]);
            assert_eq!(summary.content, written);
        }
    }

    #[test]
    fn a_due_time_goes_only_when_a_transcript_line_starts_there() {
        let starts: Vec<String> = ["00:35", "10:11", "10:15", "10:18", "10:40", "75:04"]
            .map(String::from)
            .into();
        for (due, kept) in [
            ("10:15", false),
            ("10:18", false),
            ("75:04", false),
            ("10:11〜10:40", false),
            ("10:11 - 10:40", false),
            ("[10:18]", false),
            ("【10:18】", false),
            ("(10:18)", false),
            ("（10:18）", false),
            ("0:35", false),
            ("００：３５", false),
            ("00:00", false),
            ("00:00:00", false),
            ("41:20", false),
            ("17:58", true),
            ("10:20", true),
            ("15:00", true),
            ("24:00", true),
            ("10:11〜17:58", true),
            ("Friday 10:18", true),
            ("10:18 today", true),
            ("金曜 10:18", true),
            ("12/25 10:18", true),
        ] {
            let due_date = kept.then_some(due);
            for (lang, written, without) in [
                (
                    Lang::En,
                    format!("# To-dos\n- Send it (owner: Speaker 3, due: {due})"),
                    "# To-dos\n- Send it (owner: Speaker 3)",
                ),
                (
                    Lang::Ja,
                    format!("# やること\n- 送る（担当: 話者3、期限: {due}）"),
                    "# やること\n- 送る（担当: 話者3）",
                ),
            ] {
                let minutes =
                    finish_summary(&template_by_id("minutes", lang), written.clone(), &starts);
                let expected = if kept { written.as_str() } else { without };
                assert_eq!(minutes.content, expected, "{due}");
                assert_eq!(minutes.action_items[0].due.as_deref(), due_date, "{due}");

                // Saved minutes and the action item template keep every due time.
                let saved = parse_action_items(&written);
                assert_eq!(saved[0].due.as_deref(), Some(due), "{due}");
                let list = finish_summary(
                    &template_by_id("action_items", lang),
                    written.clone(),
                    &starts,
                );
                assert_eq!(list.content, written, "{due}");
            }
        }
    }

    #[test]
    fn the_minutes_lose_a_copied_time_only_in_the_due_of_a_to_do() {
        for (lang, written, kept) in [
            (
                Lang::En,
                "# Decisions\n- Ship it (due: 10:18)\n\n# To-dos\n- Send it (owner: TBD, due: 10:18)\n- Ask (owner: Speaker 3 (due: 10:18))\n- Call (due: 15:00)\n\n# Flow\n- 10:18 Speaker 3 (due: 10:18)",
                "# Decisions\n- Ship it (due: 10:18)\n\n# To-dos\n- Send it\n- Ask (owner: Speaker 3)\n- Call (due: 15:00)\n\n# Flow\n- 10:18 Speaker 3 (due: 10:18)",
            ),
            (
                Lang::Ja,
                "# 決まったこと\n- 出す（期限: 10:18）\n\n# やること\n- 送る（担当: 話者3、期限: 10:18）\n\n# 流れ\n- 10:18 話者3（期限: 10:18）",
                "# 決まったこと\n- 出す（期限: 10:18）\n\n# やること\n- 送る（担当: 話者3）\n\n# 流れ\n- 10:18 話者3（期限: 10:18）",
            ),
        ] {
            let minutes = finish_summary(&template_by_id("minutes", lang), written.into(), &["10:18".into()]);
            assert_eq!(minutes.content, kept);
        }
    }

    #[test]
    fn a_speaker_before_the_time_of_a_line_is_the_owner() {
        let starts = ["10:18".to_string(), "54:00".to_string()];
        let speakers = [("S0", "Me"), ("S1", "Leo")].map(|(id, name)| Speaker {
            id: id.into(),
            label: id.into(),
            display_name: Some(name.into()),
        });
        for (written, kept) in [
            ("Print it (Speaker 1: 54:00)", "Print it (owner: Speaker 1)"),
            ("Print it (Speaker 1: 10:18)", "Print it (owner: Speaker 1)"),
            (
                "Print it (**speaker 1**: 54:00)",
                "Print it (owner: speaker 1)",
            ),
            ("Print it (Leo: 54:00)", "Print it (owner: Leo)"),
            ("Print it (Me: 10:18)", "Print it (owner: Me)"),
            ("刷る（話者 ３：54:00）", "刷る（担当: 話者 ３）"),
            ("刷る (話者1: 54:00)", "刷る (担当: 話者1)"),
        ] {
            let minutes = finish_summary_with_names(
                &template_by_id("minutes", Lang::En),
                format!("# To-dos\n- {written}"),
                &starts,
                &speakers,
            );
            assert_eq!(minutes.content, format!("# To-dos\n- {kept}"));
            assert!(minutes.action_items[0].assignee.is_some(), "{written}");
        }
        for written in [
            // 15:00 is no line of the transcript, so it can be when to do it.
            "Print it (Speaker 1: 15:00)",
            "Print it (Sam: 54:00)",
            "Print it (Duration: 54:00)",
            "刷る（公開: 00:00）",
            "Print it (1:54:00)",
            "Print it (54:00)",
            "Print it (see the ticket (Speaker 1: 54:00))",
        ] {
            let minutes = finish_summary_with_names(
                &template_by_id("minutes", Lang::En),
                format!("# To-dos\n- {written}"),
                &starts,
                &speakers,
            );
            assert_eq!(minutes.action_items, vec![item(written, None, None)]);
        }
    }

    #[test]
    fn a_time_stays_in_the_owner_and_the_text() {
        let written = "# To-dos\n- Call at 10:18 (owner: 10:18, due: 10:18)";
        let minutes = finish_summary(
            &template_by_id("minutes", Lang::En),
            written.into(),
            &["10:18".into()],
        );
        assert_eq!(
            minutes.action_items,
            vec![item("Call at 10:18", Some("10:18"), None)]
        );
    }

    #[test]
    fn omission_note_goes_in_front_in_the_summary_language() {
        let range = (47 * 60_000 + 10_000, 72 * 60_000 + 30_000);
        let ja = with_omission_note("# やること\n- 資料を送る（担当: 自分）", range, Lang::Ja);
        assert_eq!(
            ja,
            "※ 録音が長いため、47:10〜72:30 の内容は含まれていません。\n\n# やること\n- 資料を送る（担当: 自分）"
        );
        let minutes = finish_summary(&template_by_id("minutes", Lang::Ja), ja, &[]);
        assert_eq!(
            minutes.action_items,
            vec![item("資料を送る", Some("自分"), None)]
        );

        let en = with_omission_note("## To-dos\n- Send the deck (owner: Sam)", range, Lang::En);
        assert_eq!(
            en,
            "Note: this recording is long, so 47:10-72:30 is not covered.\n\n## To-dos\n- Send the deck (owner: Sam)"
        );
        let minutes = finish_summary(&template_by_id("minutes", Lang::En), en, &[]);
        assert_eq!(
            minutes.action_items,
            vec![item("Send the deck", Some("Sam"), None)]
        );
    }
}
