//! The names of the speakers in minutes (ADR-0082): which ones a model on this computer reads, and how a
//! name takes the place of a label in minutes that exist already.
use crate::lang::{default_speaker_label, Lang};
use crate::merge::SELF_SPEAKER_ID;
use crate::schemas::{Speaker, Summary};
use crate::store::participant::name_key;
use crate::summarize::minutes::{DUE_KEYS, OWNER_KEYS};

/// What the user is called in the minutes without a name, and `self` in minutes from before that.
const SELF_LABELS: [&str; 3] = ["自分", "Me", "self"];

/// The speakers as a local model gets them, and those whose name it cannot write. Its Japanese output has
/// no Chinese characters that Japanese does not use (ADR-0043), so 「张伟」 stays a number in the prompt and
/// goes into the answer with [`put_names_in`].
pub fn names_for_prompt(speakers: &[Speaker], lang: Lang) -> (Vec<Speaker>, Vec<Speaker>) {
    let unwritable = |s: &&Speaker| {
        let name = s.display_name.as_deref().unwrap_or_default();
        lang == Lang::Ja && name.chars().any(is_blocked)
    };
    let later: Vec<Speaker> = speakers.iter().filter(unwritable).cloned().collect();
    let mut prompt = speakers.to_vec();
    for speaker in &mut prompt {
        if later.iter().any(|s| s.id == speaker.id) {
            speaker.display_name = None;
        }
    }
    (prompt, later)
}

/// The same rule as `is_non_japanese_ideograph` in `mojiroku-llm`, which keeps these out of the output.
fn is_blocked(c: char) -> bool {
    let ideograph = matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{2FA1F}' | '\u{30000}'..='\u{3347F}');
    let encodable = !encoding_rs::SHIFT_JIS.encode(&c.to_string()).2;
    ideograph && (!encodable || matches!(c, '个' | '价'))
}

/// Minutes with the owners as the names are written. After the example `owner: NAME` in the prompt, the 4B
/// wrote "LEO" and "ME" for Leo and the user. `speakers` are those of the prompt.
pub fn owners_as_given(mut summary: Summary, speakers: &[Speaker], lang: Lang) -> Summary {
    for speaker in named(speakers, lang) {
        let name = speaker.display_name.unwrap_or_default();
        let capitals = name.to_uppercase();
        if capitals == name {
            continue;
        }
        let owner = |name: &str, end: char| format!("owner: {name}{end}");
        for end in [',', ')'] {
            summary.content = summary
                .content
                .replace(&owner(&capitals, end), &owner(&name, end));
        }
        for item in &mut summary.action_items {
            if item.assignee.as_ref() == Some(&capitals) {
                item.assignee = Some(name.clone());
            }
        }
    }
    summary
}

/// The number of the user in the prompt of a cloud AI. The others begin at 1. Unlike `self` or 「自分」,
/// 「話者0」 is no ordinary word, so it can be replaced wherever it is in the answer.
const CLOUD_SELF: &str = "S0";

/// The user in the prompt of a cloud AI, which gets no names.
pub(super) fn cloud_self(lang: Lang) -> Speaker {
    Speaker {
        id: SELF_SPEAKER_ID.into(),
        label: String::new(),
        display_name: Some(default_speaker_label(0, lang)),
    }
}

/// Minutes that call the speakers of an online meeting 「相手2」, as the transcript does (Issue #566).
pub fn with_shown_labels(mut summary: Summary, speakers: &[Speaker]) -> Summary {
    let shown = |text: &str| shown_labels_in(text, speakers);
    summary.content = shown(&summary.content);
    for item in &mut summary.action_items {
        item.text = shown(&item.text);
        item.assignee = item.assignee.as_deref().map(shown);
        item.due = item.due.as_deref().map(shown);
    }
    summary
}

pub(crate) fn shown_labels_in(text: &str, speakers: &[Speaker]) -> String {
    let online = speakers.iter().any(|s| shown_label(&s.label).is_some());
    // The user can have named somebody 「話者3」, which is no label.
    let like_label = |name: &&str| NUMBER_LABELS.iter().any(|label| name.contains(label));
    let names: Vec<&str> = (speakers.iter().filter_map(own_name).filter(like_label)).collect();
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(first) = rest.chars().next() {
        let name = names.iter().find(|name| rest.starts_with(**name));
        let kept = rest.split_at(name.map_or(first.len_utf8(), |name| name.len()));
        let group = shown_group(&out, rest, speakers).filter(|_| online && name.is_none());
        let (new, after) = group.unwrap_or_else(|| (kept.0.to_string(), kept.1));
        out.push_str(&new);
        rest = after;
    }
    out
}

/// The word and the number of a label in an online meeting, such as 「相手2」. `None` for 「話者2」.
fn shown_label(label: &str) -> Option<(&str, &str)> {
    let word = SHOWN_LABELS.iter().find(|word| label.starts_with(**word))?;
    Some(label.split_at(word.len()))
}

/// What [`name_in_text`] and the others get as the `id` of a speaker: the saved label in an online
/// meeting, so that only that one is replaced besides 「話者2」, and otherwise the ID.
pub(crate) fn label_key(id: &str, speakers: &[Speaker]) -> String {
    let mut online = speakers.iter().filter(|s| shown_label(&s.label).is_some());
    (online.find(|s| s.id == id)).map_or(id.into(), |s| s.label.clone())
}

fn number_of(id: &str) -> Option<&str> {
    (id.strip_prefix('S')).or_else(|| Some(shown_label(id)?.1))
}

/// The names or labels in the transcript for the label that `from` begins with, and what follows it. Each
/// number of 「話者2と3」 gets its own: 「相手2と同席者3」. A range stays one, and keeps 「話者」 when the people
/// in it have different labels. So does a group when 「相手2と3」 could be read as 「相手3」.
fn shown_group<'a>(before: &str, from: &'a str, speakers: &[Speaker]) -> Option<(String, &'a str)> {
    let user = ["Speaker ", "話者"][usize::from(from.starts_with("話者"))];
    let plural = from.to_ascii_lowercase().starts_with("speakers");
    let speaker = |n: u32| speakers.iter().find(|s| s.id == format!("S{n}"));
    let word = |n: u32| Some(shown_label(&speaker(n)?.label).map_or(user, |label| label.0));
    let name = |n: u32| speaker(n).and_then(own_name);
    let mut group: Vec<(u32, &str, &str)> = Vec::new(); // Number, text after it, join before it.
    let (mut join, mut rest) = ("", after_label(before, from, &NUMBER_LABELS)?);
    while let Some((number, after)) = leading_number(rest) {
        group.push((number, after, join));
        rest = next_in_group(after).map_or("", |(_, next)| next);
        join = &after[..after.len() - rest.len()];
    }
    while let [(first, ..), .., (number, after, join)] = group[..] {
        let other = |n: u32| name(n).is_some() || word(n) != word(first);
        match word(number).map(|_| are_speakers(after, join)) {
            Some(Some(true)) => break,
            Some(None) if plural && group.len() == 2 => break, // It has two numbers or more.
            Some(None) if group.iter().any(|(n, ..)| other(*n)) => return None,
            _ => group.truncate(group.len() - 1),
        }
    }
    let (mut out, mut ends_range) = (String::new(), false);
    for (i, &(number, after, join)) in group.iter().enumerate() {
        let is_range = next_in_group(after).is_some_and(|(is_range, _)| is_range);
        let last = (group.get(i + 1)).filter(|(n, ..)| is_range && *n > number);
        let mixed = last.is_some_and(|(n, ..)| (number..=*n).any(|n| word(n) != word(number)));
        let label = match name(number) {
            _ if mixed && i == 0 => return None,
            _ if ends_range => number.to_string(),
            Some(name) if last.is_none() => name.to_string(),
            _ if mixed => format!("{user}{number}"),
            _ => format!("{}{number}", word(number)?),
        };
        out = out + join + &label;
        ends_range = last.is_some();
    }
    let end = group.last()?.1;
    (!end.starts_with(COUNTED)).then_some((out, end))
}

/// Whether a further number of a group, with `join` before it, is a speaker, by what follows it. It is an
/// amount in 「話者2と1on1」, 「話者2、3か月」 and `Speaker 2 and 3 others`. `None` when that is not clear.
fn are_speakers(after: &str, join: &str) -> Option<bool> {
    const ENDS: &str = "\n)）(（]】「」』*|\"'’がはのにをもへでさかまよだな・。、,，.:：;?？とや";
    const VERBS: &str = " will would can could should must may have had has are were is was do \
        did need want agree agreed said and or to with from for on in at by as who both always \
        sometimes discuss discussed decided talked focus ";
    let rest = trim_spaces(after);
    let digit = |text: &str| trim_spaces(text).starts_with(char::is_numeric);
    let thousands = after.starts_with(',')
        && (after.get(1..4)).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    // 「1〜3日」 is an amount, but 「1〜3」 has more speakers.
    let part = after.strip_prefix(['.', '〜', '～', '~', '-', '–']);
    let part = part.is_some_and(digit) && next_in_group(after).is_none();
    // 「話者2、3、4日で」 can mean 3 or 4 days, but 「話者2と3、4日で」 has two speakers.
    let mut joins = [join.trim(), "から", "・", "to ", "or "].into_iter();
    let mut words = rest.split(|c: char| !c.is_ascii_alphabetic());
    match words.next().unwrap_or_default() {
        _ if thousands || part || is_amount(after) => Some(false),
        _ if joins.any(|join| rest.strip_prefix(join).is_some_and(digit)) => None,
        "" => (rest.is_empty() || rest.starts_with(|c| ENDS.contains(c))).then_some(true),
        word if VERBS.contains(&format!(" {word} ")) => Some(true),
        noun => (noun.ends_with('s') && !noun.ends_with("ss")).then_some(false), // Not `express`.
    }
}

/// The answer of a cloud AI with the names of the speakers, and 「自分」 or "Me" for a user without one.
pub fn name_cloud_answer(summary: Summary, speakers: &[Speaker], lang: Lang) -> Summary {
    let named = named(speakers, lang);
    let mut speakers = speakers.to_vec();
    for speaker in &mut speakers {
        let with_name = named.iter().find(|s| s.id == speaker.id);
        speaker.display_name = with_name.and_then(|s| s.display_name.clone());
        if speaker.id == SELF_SPEAKER_ID {
            speaker.id = CLOUD_SELF.into();
        }
    }
    with_shown_labels(put_names_in(summary, &speakers), &speakers)
}

/// The answer of a model that got labels for `speakers`, with their names.
pub fn put_names_in(mut summary: Summary, speakers: &[Speaker]) -> Summary {
    for speaker in speakers {
        let Some(name) = speaker.display_name.as_deref() else {
            continue;
        };
        if let Some(content) = name_in_text(&summary.content, &speaker.id, name) {
            summary.content = content;
        }
        for item in &mut summary.action_items {
            if let Some(text) = name_in_text(&item.text, &speaker.id, name) {
                item.text = text;
            }
            let due = item.due.as_deref();
            if let Some(due) = due.and_then(|due| name_in_text(due, &speaker.id, name)) {
                item.due = Some(due);
            }
            let owner = item.assignee.as_deref();
            if let Some(owner) = owner.and_then(|o| name_as_owner(o, &speaker.id, name)) {
                item.assignee = Some(owner);
            }
        }
    }
    if let Some(content) = names_as_owners_in_text(&summary.content, speakers) {
        summary.content = content;
    }
    for item in &mut summary.action_items {
        let owner = item.assignee.as_deref();
        if let Some(names) = owner.and_then(|o| names_as_owners(o, speakers)) {
            item.assignee = Some(names);
        }
    }
    summary
}

/// The speakers with a name, and the user, who is 「自分」 without one. The others get the default
/// label in the language of the prompt, which their saved label need not have.
pub(super) fn named(speakers: &[Speaker], lang: Lang) -> Vec<Speaker> {
    let me = match lang {
        Lang::Ja => SELF_LABELS[0],
        Lang::En => SELF_LABELS[1],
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

/// The text of minutes with `name` where the speaker `id` had only a label. `None` when nothing
/// changes. The labels of the user are ordinary words, so only those that own a to-do are replaced: see
/// [`has_label`].
pub(crate) fn name_in_text(text: &str, id: &str, name: &str) -> Option<String> {
    let out = if id == SELF_SPEAKER_ID {
        change_owners(text, |owner| own_name_as_owner(owner, name))
    } else {
        let named = name_for_number(text, id, name)?;
        if named == text {
            return None;
        }
        change_owners(&named, |owner| once(owner, name))
    };
    (out != text).then_some(out)
}

/// The same for the owner of a to-do.
pub(crate) fn name_as_owner(owner: &str, id: &str, name: &str) -> Option<String> {
    if id == SELF_SPEAKER_ID {
        let out = own_name_as_owner(owner, name);
        return (out != owner).then_some(out);
    }
    let named = name_for_number(owner, id, name)?;
    (named != owner).then(|| once(&named, name))
}

/// The owners with `name` only once. The speaker separation can split one person into two speakers, and
/// the user then gives both the same name: 「話者2、話者3」 would become 「田中、田中」.
fn once(owners: &str, name: &str) -> String {
    let mut out = String::with_capacity(owners.len());
    let mut has_name = false;
    // The join before a part goes together with it.
    let (mut join, mut rest) = ("", owners);
    loop {
        let mut places = rest.char_indices().map(|(at, _)| at);
        let next = places.find_map(|at| {
            let join = OWNER_JOINS.iter().find(|j| rest[at..].starts_with(**j))?;
            Some((at, at + join.len()))
        });
        let (part, after) = next.map_or((rest, ""), |(at, end)| (&rest[..at], &rest[end..]));
        let is_name = part.trim() == name;
        if is_name && has_name {
            out.truncate(out.trim_end().len());
        } else {
            out.push_str(join);
            out.push_str(part);
        }
        has_name |= is_name;
        let Some((at, end)) = next else {
            return out;
        };
        (join, rest) = (&rest[at..end], after);
    }
}

/// What stands between two owners.
const OWNER_JOINS: [&str; 11] = [
    "、", ",", "，", "・", "/", "／", "&", "＆", "と", "and ", "or ",
];

/// 「自分、田中」 and "Me and Leo" have two owners. A label is one of them when nothing but a joining word or
/// a bracket stands next to it: 「自分の上司」, "Meg" and "self-service team" are others.
fn own_name_as_owner(owner: &str, name: &str) -> String {
    const JOINS: [&str; 11] = OWNER_JOINS;
    for label in SELF_LABELS {
        for (at, _) in owner.match_indices(label) {
            let (before, after) = (&owner[..at], &owner[at + label.len()..]);
            let (left, right) = (before.trim_end(), after.trim_start());
            let first = left.is_empty()
                || JOINS.iter().any(|join| left.ends_with(join.trim_end()))
                    && !before.ends_with(|c: char| c.is_ascii_alphabetic());
            let last = right.is_empty()
                || right.starts_with(['（', '('])
                || JOINS.iter().any(|join| right.starts_with(join))
                    && !after.starts_with(|c: char| c.is_ascii_alphabetic());
            if first && last {
                return format!("{before}{name}{after}");
            }
        }
    }
    owner.to_string()
}

/// The owners in the text of minutes, each changed by `change`. They stand between 「担当：」 and the due
/// time or the closing bracket, as in the parser of the to-dos (`minutes::detail_fields`).
fn change_owners(text: &str, change: impl Fn(&str) -> String) -> String {
    // The same length in bytes, so the places are the same.
    let lower = |text: &str| text.to_ascii_lowercase();
    let mut out = text.to_string();
    let keys = OWNER_KEYS.iter();
    for key in keys.flat_map(|key| [format!("{key}："), format!("{key}:")]) {
        let mut from = 0;
        while let Some(at) = lower(&out[from..]).find(&key) {
            let at = from + at + key.len();
            let mut depth = 0;
            let ends = |(i, c): &(usize, char)| {
                match c {
                    '（' | '(' => depth += 1,
                    '）' | ')' if depth > 0 => depth -= 1,
                    '）' | ')' | '\n' => return true,
                    '、' | ',' | '，' | ';' | '；' | '/' if depth == 0 => {
                        let next = lower(out[at + i + c.len_utf8()..].trim_start());
                        return DUE_KEYS.iter().any(|key| next.starts_with(key));
                    }
                    _ => {}
                }
                false
            };
            let end = out[at..].char_indices().find(ends);
            let end = end.map_or(out.len(), |(end, _)| at + end);
            let owner = change(&out[at..end]);
            from = at + owner.len();
            out.replace_range(at..end, &owner);
        }
    }
    out
}

fn own_name(speaker: &Speaker) -> Option<&str> {
    let name = speaker.display_name.as_deref();
    name.filter(|name| !name.trim().is_empty())
}

/// The names of a to-do's owners when the whole field is one label with several numbers, such as
/// 「話者 2,3」, and every one of them has a name. A person whose voice was split into two speakers has
/// the same name twice and is written once. A range such as 「話者2〜4」 stays as it is, and so does a
/// group elsewhere in the text, where `Speaker 2, 3 copies` can mean something else.
pub(crate) fn names_as_owners(owner: &str, speakers: &[Speaker]) -> Option<String> {
    let name_of = |number: u32| {
        let find = |id: &str| speakers.iter().find(|s| s.id == id);
        let speaker = find(&format!("S{number}"));
        if number > 0 || speaker.is_some() {
            return speaker.and_then(own_name);
        }
        // Minutes by a cloud AI call the user 0: see [`CLOUD_SELF`].
        let me = SELF_LABELS[usize::from(!owner.contains("話者"))];
        find(SELF_SPEAKER_ID).map(|user| own_name(user).unwrap_or(me))
    };
    let mut rest = after_label("", owner.trim(), &NUMBER_LABELS)?;
    let mut names: Vec<&str> = Vec::new();
    let mut out = String::new();
    let mut join = "";
    loop {
        let (number, after) = leading_number(rest)?;
        let name = name_of(number)?;
        if !names.contains(&name) {
            out.push_str(if names.is_empty() { "" } else { join });
            out.push_str(name);
            names.push(name);
        }
        let Some((false, next)) = next_in_group(after) else {
            let has_more = !after.trim().is_empty();
            return (!has_more).then_some(out);
        };
        join = &after[..after.len() - next.len()];
        rest = next;
    }
}

/// The same in the text of minutes. `None` when nothing changes.
pub(crate) fn names_as_owners_in_text(text: &str, speakers: &[Speaker]) -> Option<String> {
    let out = change_owners(text, |owner| {
        let start = owner.len() - owner.trim_start().len();
        names_as_owners(owner, speakers).map_or_else(
            || owner.to_string(),
            |names| format!("{}{names}", &owner[..start]),
        )
    });
    (out != text).then_some(out)
}

/// `text` with `name` for each `word` that is not a part of a longer one, such as `self-service`.
fn replace_word(text: &str, word: &str, name: &str) -> String {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(word) {
        let (before, after) = (&rest[..at], &rest[at + word.len()..]);
        let whole = !after.starts_with(part)
            && !before.ends_with(part)
            && !(before.is_empty() && out.ends_with(part));
        out.push_str(before);
        out.push_str(if whole { name } else { word });
        rest = after;
    }
    out + rest
}

/// Whether the text may still call the speaker `id` by a label, also as a later one of 「話者2と3」.
pub(crate) fn has_label(text: &str, id: &str) -> bool {
    if id == SELF_SPEAKER_ID {
        let word = |label: &&str| replace_word(text, label, "") != text;
        return text.contains(SELF_LABELS[0]) || SELF_LABELS[1..].iter().any(word);
    }
    let Some(number) = number_of(id).and_then(|n| n.parse::<u32>().ok()) else {
        return false;
    };
    let in_group = |(i, _): (usize, char)| {
        let mut rest = after_label(&text[..i], &text[i..], &NUMBER_LABELS)
            .or_else(|| after_shown_label(&text[..i], &text[i..], id))
            .unwrap_or_default();
        let mut range_from = None;
        while let Some((said, after)) = leading_number(rest) {
            let another = next_in_group(after);
            if another.is_none() && after.starts_with(COUNTED) {
                return false;
            }
            if (range_from.unwrap_or(said)..=said).contains(&number) {
                return true;
            }
            range_from = another.and_then(|(is_range, _)| is_range.then_some(said));
            rest = another.map_or("", |(_, rest)| rest);
        }
        false
    };
    let alone = |(i, _): (usize, char)| label_end(&text[..i], &text[i..], id).is_some();
    text.char_indices().any(|at| alone(at) || in_group(at))
}

/// The number at the start of `text`, also in full-width digits, and what follows it.
fn leading_number(text: &str) -> Option<(u32, &str)> {
    let is_digit = |c: char| c.is_ascii_digit() || ('０'..='９').contains(&c);
    let after = text.trim_start_matches(is_digit);
    let digits = name_key(&text[..text.len() - after.len()]);
    Some((digits.parse().ok()?, after))
}

/// The labels of an online meeting, by `merge::guest_speaker` and `room::speaker`, before the number.
const SHOWN_LABELS: [&str; 4] = ["相手", "同席者", "Guest ", "In-room "];

/// What makes the number after a label an amount: 「話者2人」, 「取引相手2社」.
pub(super) const COUNTED: [char; 3] = ['人', '名', '社'];

/// How the models write a speaker before the number.
const NUMBER_LABELS: [&str; 8] = [
    "話者 ",
    "話者",
    "Speaker ",
    "speaker ",
    "SPEAKER ",
    "Speakers ",
    "speakers ",
    "SPEAKERS ",
];

/// What follows the label of the speaker `number` that `from` begins with, as in 「話者２」, `SPEAKER 2`
/// and 「話者 2」, which the models also write. 「話者2人」 is a number of people.
fn label_end<'a>(before: &str, from: &'a str, id: &str) -> Option<&'a str> {
    let number = number_of(id)?;
    let wide: String = number
        .bytes()
        .filter_map(|b| char::from_u32(u32::from('０') + u32::from(b) - u32::from(b'0')))
        .collect();
    // "Speakers 2" has more than one number, so it is none.
    let label = after_label(before, from, &NUMBER_LABELS[..5])
        .or_else(|| after_shown_label(before, from, id))?;
    let after = label
        .strip_prefix(number)
        .or_else(|| label.strip_prefix(&wide))?;
    let longer = |c: char| c.is_numeric() || COUNTED.contains(&c);
    (!after.starts_with(longer)).then_some(after)
}

/// The same when `id` is a [`label_key`] of an online meeting. 「相手」 is an ordinary word too, so
/// 「対戦相手2」, 「相手2チーム」 and 「相手2か月」 have no label, but 「来週相手2が」 has one.
fn after_shown_label<'a>(before: &str, from: &'a str, id: &str) -> Option<&'a str> {
    let mut nouns = "対戦 取引 交渉 商談 相談 競争 通話 会話".split(' ');
    let label = after_label(before, from, &[shown_label(id)?.0])?;
    let (_, after) = leading_number(label)?;
    (!nouns.any(|noun| before.ends_with(noun)) && !is_amount(after)).then_some(label)
}

/// Whether a unit follows a number, as in 「3か月」 and `1on1`, but not the 「か」 of 「相手1か相手2」.
fn is_amount(after: &str) -> bool {
    let mut units = "か月 ヶ月 カ月 か国 か所 か年 つ 件 組 チーム".split(' ');
    after.starts_with(|c: char| c.is_ascii_alphabetic()) || units.any(|u| after.starts_with(u))
}

/// What follows one of `labels` at the start of `from`, unless it is the end of a word such as
/// `loudspeaker`.
fn after_label<'a>(before: &str, from: &'a str, labels: &[&str]) -> Option<&'a str> {
    let inside = from.starts_with(|c: char| c.is_ascii())
        && before.ends_with(|c: char| c.is_ascii_alphabetic());
    let mut labels = labels.iter().filter(|_| !inside);
    labels.find_map(|label| from.strip_prefix(label))
}

/// What begins with the next number after a label, as in 「話者2と3」 and `Speaker 2-4`. The 3 of
/// 「話者2、3日まで」 has a unit and is no speaker. `true` when the numbers between the two belong to the
/// group as well.
fn next_in_group(after: &str) -> Option<(bool, &str)> {
    const RANGES: [&str; 7] = ["to ", "から", "〜", "～", "~", "-", "–"];
    const JOINS: [&str; 10] = ["と", "、", "・", "，", ",", "&", "and ", "or ", "/", "／"];
    let is_unit = |after: &str| {
        let mut chars = after.chars();
        let time_or_date = chars.next().is_some_and(|c| ":：/／".contains(c))
            && chars.next().is_some_and(char::is_numeric);
        let word = after.trim_start().to_ascii_lowercase();
        // Other kanji can follow a speaker: 「話者1と3両方」.
        const UNITS: &str =
            "日時分秒週月年人名社件組円万千百億回個本枚台点部章版番割階号歳冊行度倍営項種案拠店段者票期";
        let written = |c: char| UNITS.contains(c) || ('ァ'..='ヺ').contains(&c);
        time_or_date
            || after.starts_with('つ')
            || ["am", "pm", "a.m", "p.m"]
                .iter()
                .any(|u| word.starts_with(u) && !word[u.len()..].starts_with(char::is_alphabetic))
            || after.starts_with(written)
    };
    let ranges = RANGES.iter().map(|join| (true, join));
    let joins = ranges.chain(JOINS.iter().map(|join| (false, join)));
    joins.into_iter().find_map(|(is_range, join)| {
        let rest = trim_spaces(trim_spaces(after).strip_prefix(join)?);
        let rest = ["and ", "or "]
            .iter()
            .find_map(|join| rest.strip_prefix(join))
            .unwrap_or(rest);
        let (_, after) = leading_number(rest)?;
        let is_speaker = !is_unit(after) && are_speakers(after, join) != Some(false);
        is_speaker.then_some((is_range, rest))
    })
}

/// Not over the end of a line: the next one can begin with "- 3 laptops".
fn trim_spaces(text: &str) -> &str {
    text.trim_start_matches([' ', '\t', '\u{3000}'])
}

/// Labels of several speakers in one stay: see [`next_in_group`].
fn name_for_number(text: &str, id: &str, name: &str) -> Option<String> {
    let number = number_of(id)?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let alone = |after: &&str| next_in_group(after).is_none();
        if let Some(after) = label_end(&out, rest, id).filter(alone) {
            out.push_str(name);
            rest = after;
        } else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    Some(out)
}

/// Whether minutes may call somebody by `name`, or by a part of it. The model often writes only the
/// family name. Where that ends in 「佐藤花子」 cannot be told, so its first character is enough, and
/// English minutes can have a Japanese name in Latin letters. A notice too many costs less than a wrong
/// name without one.
pub(crate) fn may_have_name(text: &str, name: &str) -> bool {
    // Models write ’ in English too. "Leo-led" has the name.
    let key = |text: &str| {
        name_key(text)
            .replace(['’', '‘', 'ʼ'], "'")
            .replace(['‐', '‑', '-'], " ")
    };
    let (text, name) = (key(text), key(name));
    let latin = |part: &str| part.chars().all(|c| c < '\u{250}' || !c.is_alphabetic());
    let spelled_in_latin = latin(&text) && !latin(&name);
    spelled_in_latin
        || name
            .split_whitespace()
            .any(|part| match part.chars().next() {
                Some(_) if latin(part) => replace_word(&text, part, "") != text,
                Some(first) => text.contains(first),
                None => false,
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speaker(id: &str, name: Option<&str>) -> Speaker {
        Speaker {
            id: id.into(),
            label: id.into(),
            display_name: name.map(Into::into),
        }
    }

    #[test]
    fn a_name_takes_the_place_of_its_label_only() {
        let named = |text: &str| name_in_text(text, "S2", "田中");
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
            ("話者2、3日までに送る", "田中、3日までに送る"),
            ("話者2と10時に会う", "田中と10時に会う"),
            ("話者2、10:30まで", "田中、10:30まで"),
            ("話者2、5/8まで", "田中、5/8まで"),
            ("Speaker 2, 3 pm", "田中, 3 pm"),
            ("owner: SPEAKER 2", "owner: 田中"),
            ("## Speaker 2\n- 3 laptops", "## 田中\n- 3 laptops"),
            ("担当：話者２", "担当：田中"),
        ] {
            assert_eq!(named(text).as_deref(), Some(want));
        }
        for text in [
            "話者20",
            "話者2人で決めた",
            "話者2と3が送る",
            "話者2〜4",
            "Speaker 2 and 3",
            "Speaker 2/3",
            "Speaker 2, and 3",
            "Speaker 2 to 4",
            "話者2から4",
            "loudspeaker 2",
            "Speakers 2, 3",
            "話者1",
            "会話の話",
        ] {
            assert_eq!(named(text), None, "{text}");
        }
    }

    #[test]
    fn a_label_with_several_numbers_becomes_the_names_of_the_owners() {
        let speakers = [
            speaker("self", None),
            speaker("S1", None),
            speaker("S2", Some("田中")),
            speaker("S3", Some("田中")),
            speaker("S4", Some("佐藤")),
        ];
        for (owner, want) in [
            // One voice that became two speakers.
            ("話者 2,3", Some("田中")),
            ("話者2と4", Some("田中と佐藤")),
            ("話者2、3、4", Some("田中、佐藤")),
            ("Speakers 2 and 4", Some("田中 and 佐藤")),
            ("話者２・４", Some("田中・佐藤")),
            ("話者1と2", None),
            ("話者2と9", None),
            ("話者2〜4", None),
            ("Speaker 2, 4 copies", None),
            ("話者2と4の部下", None),
            // The user in minutes by a cloud AI.
            ("話者0と2", Some("自分と田中")),
            ("Speakers 0 and 4", Some("Me and 佐藤")),
            ("田中", None),
        ] {
            assert_eq!(
                names_as_owners(owner, &speakers).as_deref(),
                want,
                "{owner}"
            );
        }
        assert_eq!(
            names_as_owners_in_text(
                "話者 2,3の案\n- 送る（担当: 話者 2,3、期限: 5日）\n- 直す（担当: 話者 2,4）",
                &speakers
            )
            .as_deref(),
            Some("話者 2,3の案\n- 送る（担当: 田中、期限: 5日）\n- 直す（担当: 田中,佐藤）")
        );
        assert_eq!(
            names_as_owners_in_text("（担当: 話者1と2）", &speakers),
            None
        );
    }

    #[test]
    fn every_way_to_write_the_owner_gets_the_names() {
        let speakers = [speaker("S2", Some("田中")), speaker("S4", Some("佐藤"))];
        assert_eq!(
            names_as_owners_in_text(
                "（担当者：話者2と4）(Owner: Speakers 2 and 4, Due: May 5)",
                &speakers
            )
            .as_deref(),
            Some("（担当者：田中と佐藤）(Owner: 田中 and 佐藤, Due: May 5)")
        );
    }

    #[test]
    fn an_owner_is_written_once() {
        for (owner, want) in [
            ("田中、話者3", "田中"),
            ("田中と佐藤と話者3", "田中と佐藤"),
            ("田中 and Speaker 3", "田中"),
            ("話者3、佐藤", "田中、佐藤"),
            ("話者3、田中さん", "田中、田中さん"),
        ] {
            assert_eq!(name_as_owner(owner, "S3", "田中").as_deref(), Some(want));
        }
        assert_eq!(
            name_in_text(
                "田中と話者3が話す\n- 送る（担当: 田中、話者3、期限: 5日）",
                "S3",
                "田中"
            )
            .as_deref(),
            Some("田中と田中が話す\n- 送る（担当: 田中、期限: 5日）")
        );
    }

    #[test]
    fn the_users_own_name_goes_to_their_to_dos() {
        let named = |text: &str| name_in_text(text, "self", "佐藤");
        assert_eq!(
            named("- 自分で送る（担当：自分、期限：5日）").as_deref(),
            Some("- 自分で送る（担当：佐藤、期限：5日）")
        );
        assert_eq!(
            named("- Send it (owner: Me)\n- Call (owner: self)").as_deref(),
            Some("- Send it (owner: 佐藤)\n- Call (owner: 佐藤)")
        );
        assert_eq!(named("- Send it (owner: Meg)"), None);
        assert_eq!(named("Fill in the self assessment").as_deref(), None);
        assert_eq!(name_as_owner("Me", "self", "佐藤").as_deref(), Some("佐藤"));
        assert_eq!(name_as_owner("Meg", "self", "佐藤"), None);
        assert_eq!(
            name_as_owner("自分、田中", "self", "佐藤").as_deref(),
            Some("佐藤、田中")
        );
        assert_eq!(
            name_as_owner("話者2", "S2", "田中").as_deref(),
            Some("田中")
        );
        assert!(has_label("自分が送る", "self") && has_label("Me and Mia", "self"));
        assert!(!has_label("Meg uses the self-service portal", "self"));
        assert!(has_label("話者2と3が送る", "S2") && !has_label("話者2人で送る", "S2"));
        for (owner, want) in [
            ("Me and Leo", Some("佐藤 and Leo")),
            ("Me or Leo", Some("佐藤 or Leo")),
            ("自分（経理）", Some("佐藤（経理）")),
            ("Leo & Me", Some("Leo & 佐藤")),
            ("田中と自分", Some("田中と佐藤")),
            ("自分の上司", None),
            ("self-service team", None),
            ("self study group", None),
            ("Meand Leo", None),
        ] {
            assert_eq!(name_as_owner(owner, "self", "佐藤").as_deref(), want);
        }
        for text in [
            "話者 2と3が送る",
            "話者２と３",
            "SPEAKER 2 and 3",
            "話者2〜4",
            "Speaker 2-4",
        ] {
            assert!(has_label(text, "S3"), "{text}");
        }
        assert!(!has_label("Test loudspeakers 2 and 3", "S3"));
        for (text, want) in [
            ("（担当：自分と田中）", "（担当：佐藤と田中）"),
            ("(owner: Me; due: 1/5)", "(owner: 佐藤; due: 1/5)"),
            (
                "(owner: Leo (Sales) and Me, due: May 5)",
                "(owner: Leo (Sales) and 佐藤, due: May 5)",
            ),
            (
                "（担当: 田中と自分、期限: 5日）",
                "（担当: 田中と佐藤、期限: 5日）",
            ),
            (
                "(owner: Leo and Me, due: May 5)",
                "(owner: Leo and 佐藤, due: May 5)",
            ),
        ] {
            assert_eq!(named(text).as_deref(), Some(want));
        }
        assert_eq!(
            name_in_text("（担当: 自分）", "self", "自分（佐藤）").as_deref(),
            Some("（担当: 自分（佐藤））")
        );
        assert!(!has_label("話者2、3つの案を出す", "S3"));
        assert!(!has_label("話者2と4", "S3") && !has_label("話者2〜4", "S5"));
        assert!(has_label("話者2と3が送る", "S3") && has_label("Speakers 2 and 3", "S3"));
        assert!(!has_label("話者2、3日まで", "S3") && !has_label("話者23", "S3"));
    }

    #[test]
    fn a_cloud_answer_gets_the_users_name_everywhere() {
        let answer = |content: &str| Summary {
            template_id: "summary".into(),
            content: content.into(),
            action_items: vec![],
            stale: false,
        };
        for (name, lang, content, want) in [
            (
                Some("佐藤"),
                Lang::Ja,
                "話者0が話す（担当：話者0）",
                "佐藤が話す（担当：佐藤）",
            ),
            (None, Lang::Ja, "担当: 話者0", "担当: 自分"),
            (
                Some("Sato"),
                Lang::En,
                "Speaker 0 fills in the self assessment",
                "Sato fills in the self assessment",
            ),
        ] {
            let named = name_cloud_answer(answer(content), &[speaker("self", name)], lang);
            assert_eq!(named.content, want);
        }
    }

    /// Speakers 1 to 3 with these labels in the transcript.
    fn labelled(labels: [&str; 3]) -> [Speaker; 3] {
        labels.map(|label| Speaker {
            label: label.into(),
            ..speaker(&format!("S{}", &label[label.len() - 1..]), None)
        })
    }

    #[test]
    fn nameless_speakers_are_called_as_in_the_transcript() {
        let ja = labelled(["相手1", "相手2", "同席者3"]);
        let en = labelled(["Guest 1", "Guest 2", "In-room 3"]);
        // Outside an online meeting the transcript has 「話者2」 too.
        let one_track = labelled(["話者1", "話者2", "話者3"]);
        assert_eq!(shown_labels_in("話者 2と3", &one_track), "話者 2と3");
        // Without 「→」 the text stays as it is.
        let cases = "（担当: 話者 ３）→（担当: 同席者3） | 話者2と3、話者1、2→相手2と同席者3、相手1、相手2
            話者1〜2と3→相手1〜2と同席者3 | 話者1〜3 | 話者2と1〜3→相手2と話者1〜3 | 話者2、3、4日で | 話者2、3・4日
            話者2から1〜3日で→相手2から1〜3日で | 話者2と1on1を実施→相手2と1on1を実施 | 話者2人で話者9と話す
            話者2、3か月以内→相手2、3か月以内 | 話者2、1,000円→相手2、1,000円 | 話者1と3両方が賛成 | 話者1、2と3全員
            話者2と3から連絡→相手2と同席者3から連絡 | 話者2と3、5日まで→相手2と同席者3、5日まで | 話者1、2〜3→相手1、話者2〜3
            話者1から5,000円→相手1から5,000円 | 話者1と2両方→相手1と2両方 | 話者1、3営業日→相手1、3営業日
            話者1と3など→相手1と同席者3など | 話者1と3・話者2→相手1と同席者3・相手2 | 話者1、3ページ→相手1、3ページ
            (owner: SPEAKER 3)→(owner: In-room 3) | Speaker 2 and 3's→Guest 2 and In-room 3's | Speaker 2 and 3 send
            Speakers 1, 2 agree→Guest 1, Guest 2 agree | Speaker 2 and 3 others→Guest 2 and 3 others
            Speaker 2, 3 copies→Guest 2, 3 copies | Speaker 2 and 3 will→Guest 2 and In-room 3 will
            Speaker 2 to 3 engineers→Guest 2 to 3 engineers | Speaker 1 and 3 express | Speaker 1, 3 pm→Guest 1, 3 pm
            Speakers 1 & 2, 3 ads→Guest 1 & Guest 2, 3 ads | Speakers 1 and 2, 3 new | Speaker 2, 3 or 4 days
            Speakers 1 and 3 amended→Guest 1 and In-room 3 amended | Speakers 1, 3 express→Guest 1, In-room 3 express";
        for case in cases.split(['|', '\n']).map(str::trim) {
            let (text, want) = case.split_once('→').unwrap_or((case, case));
            let speakers = if text.contains("話者") { &ja } else { &en };
            assert_eq!(shown_labels_in(text, speakers), want);
        }
    }

    #[test]
    fn a_cloud_answer_gets_names_and_the_labels_of_the_transcript() {
        let answer = r#"{"template_id": "minutes", "content": "- 来週話者1か話者2、話者1と2 (担当: 話者0と3)",
            "action_items": [{"text": "話者1と2が送る", "assignee": "話者0と3", "due": "話者2の連絡後"}]}"#;
        let answer: Summary = serde_json::from_str(answer).unwrap();
        let mut speakers = labelled(["相手1", "相手2", "同席者3"]).to_vec();
        speakers[0].display_name = Some("田中".into());
        speakers.push(speaker("self", None));
        let named = name_cloud_answer(answer, &speakers, Lang::Ja);
        let want = "- 来週田中か相手2、田中と相手2 (担当: 自分と同席者3)";
        assert_eq!(named.content, want);
        speakers[0].display_name = Some("話者3B".into());
        assert_eq!(shown_labels_in("話者3Bと3", &speakers), "話者3Bと3");
        let item = &named.action_items[0];
        assert_eq!(item.assignee.as_deref(), Some("自分と同席者3"));
        assert_eq!(item.due.as_deref(), Some("相手2の連絡後"));
    }

    #[test]
    fn a_name_takes_the_place_of_a_label_of_the_transcript() {
        for (id, text, want) in [
            ("相手2", "担当: 相手2", Some("担当: 田中")),
            ("同席者2", "同席者2と相手1", Some("田中と相手1")),
            ("Guest 2", "Guest 2 or In-room 3", Some("田中 or In-room 3")),
            ("相手2", "相手2人と取引相手2社、相手20、対戦相手2", None),
            ("相手2", "相手2チーム、取引相手2件、相手2か月", None),
            ("相手2", "来週相手2か相手1", Some("来週田中か相手1")),
            ("相手2", "相手2側", Some("田中側")),
            ("相手2", "相手2と1on1を実施", Some("田中と1on1を実施")),
            ("相手2", "相手2、1,000円", Some("田中、1,000円")),
            ("Guest 2", "Guest 2, 3 copies", Some("田中, 3 copies")),
            ("Guest 3", "Guest 2, 3 copies", None),
            // The transcript calls them something else.
            ("S2", "相手2が送る", None),
        ] {
            assert_eq!(name_in_text(text, id, "田中").as_deref(), want, "{text}");
            assert_eq!(has_label(text, id), want.is_some(), "{text}");
        }
    }

    #[test]
    fn an_owner_in_capitals_gets_the_name_as_given() {
        let answer = Summary {
            template_id: "minutes".into(),
            content: "- Send it (owner: LEO, due: May 6)\n- Call (owner: ME)".into(),
            action_items: vec![crate::schemas::ActionItem {
                text: "Call".into(),
                assignee: Some("ME".into()),
                due: None,
                done: false,
            }],
            stale: false,
        };
        let speakers = [speaker("self", None), speaker("S1", Some("Leo"))];
        let given = owners_as_given(answer, &speakers, Lang::En);
        assert_eq!(
            given.content,
            "- Send it (owner: Leo, due: May 6)\n- Call (owner: Me)"
        );
        assert_eq!(given.action_items[0].assignee.as_deref(), Some("Me"));
    }

    #[test]
    fn an_old_name_is_found_by_a_part_of_it() {
        for (text, name) in [
            ("担当: 佐藤", "佐藤花子"),
            ("担当: 佐藤花子", "佐藤 花子"),
            ("owner: Hall", "Emma Hall"),
            ("owner: EMMA", "Emma Hall"),
            ("owner: K", "K"),
            ("owner: Alice", "Ａｌｉｃｅ"),
            ("Sato’s draft – by Friday", "佐藤 花子"),
        ] {
            assert!(may_have_name(text, name), "{name}");
        }
        assert!(may_have_name("Leo–Mia sync", "Leo") && may_have_name("Leo‑led review", "Leo"));
        assert!(may_have_name("owner: O'Brien", "O’Brien"));
        assert!(!may_have_name("A plan for Jo", "J Smith"));
        assert!(!may_have_name("A plan for Joan", "Jo"));
        assert!(!may_have_name("担当: 田中", "佐藤花子"));
    }

    #[test]
    fn a_name_that_the_model_cannot_write_goes_into_its_answer() {
        let speakers = [
            speaker("S1", Some("张伟")),
            speaker("S2", Some("髙橋")),
            speaker("S3", Some("José 김민수")),
        ];
        let (prompt, later) = names_for_prompt(&speakers, Lang::Ja);
        assert_eq!(prompt[0].display_name, None);
        assert_eq!(prompt[1].display_name.as_deref(), Some("髙橋"));
        assert_eq!(later.len(), 1);
        assert!(names_for_prompt(&speakers, Lang::En).1.is_empty());

        let answer = Summary {
            template_id: "minutes".into(),
            content: "- 送る (担当: 話者1)".into(),
            action_items: vec![crate::schemas::ActionItem {
                text: "話者1が送る".into(),
                assignee: Some("話者1".into()),
                due: None,
                done: false,
            }],
            stale: false,
        };
        let named = put_names_in(answer, &later);
        assert_eq!(named.content, "- 送る (担当: 张伟)");
        assert_eq!(named.action_items[0].text, "张伟が送る");
        assert_eq!(named.action_items[0].assignee.as_deref(), Some("张伟"));
    }
}
