//! The names of the speakers in minutes (ADR-0082): which ones a model on this computer reads, and how a
//! name takes the place of a label in minutes that exist already.
use crate::lang::{default_speaker_label, Lang};
use crate::merge::SELF_SPEAKER_ID;
use crate::schemas::{Speaker, Summary};
use crate::store::participant::{name_key, person_key};
use crate::summarize::minutes::{DUE_KEYS, OWNER_KEYS};

/// What the user is called in the minutes without a name, and `self` in minutes from before that.
const SELF_LABELS: [&str; 3] = ["自分", "Me", "self"];

/// The speakers as a local model gets them, and those that go into its answer with [`put_names_in`]. Its
/// Japanese output has no Chinese characters that Japanese does not use (ADR-0043), so 「张伟」 stays a number
/// in the prompt. So does a speaker without a name: see [`with_labels`].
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
    (prompt, with_labels(later, speakers))
}

/// `named` and the speakers without a name whom the screen calls 「相手2」 or 「同席者3」, with that label as
/// their name. The model gets every number after 「話者」, and the reader would look for a 「話者2」 that the
/// transcript does not have.
fn with_labels(mut named: Vec<Speaker>, speakers: &[Speaker]) -> Vec<Speaker> {
    for speaker in speakers.iter().filter(|s| own_name(s).is_none()) {
        if let Some(label) = meeting_label(speaker) {
            named.push(Speaker {
                display_name: Some(label.into()),
                ..speaker.clone()
            });
        }
    }
    named
}

/// What the labels of [`meeting_label`] have before the number.
const MEETING_LABELS: [&str; 4] = ["相手", "同席者", "Guest ", "In-room "];

/// The label of a speaker of a two-track meeting (`merge::guest_speaker` and `room::speaker`), when it has
/// the number that the prompt has.
fn meeting_label(speaker: &Speaker) -> Option<&str> {
    let before = speaker.label.strip_suffix(speaker.id.strip_prefix('S')?)?;
    MEETING_LABELS.contains(&before).then_some(&speaker.label)
}

/// The text of minutes with 「相手2」 for 「話者2」, as in new ones: see [`with_labels`].
pub(crate) fn text_with_labels(text: &str, speakers: &[Speaker]) -> String {
    let replace = |text: String, s: Speaker| {
        let name = s.display_name.as_deref().unwrap_or_default();
        name_in_text(&text, &s, name).unwrap_or(text)
    };
    with_labels(Vec::new(), speakers)
        .into_iter()
        .fold(text.to_string(), replace)
}

/// The text without 「相手2」 and the like. The model reads these labels, but nobody says them.
pub(crate) fn without_meeting_labels(text: &str, speakers: &[Speaker]) -> String {
    let remove = |text: String, s: &Speaker| name_for_label(&text, s, " ").unwrap_or(text);
    let labelled = speakers.iter().filter(|s| meeting_label(s).is_some());
    labelled.fold(text.to_string(), remove)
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

/// The answer of a cloud AI with the names of the speakers, and 「自分」 or "Me" for a user without one.
/// The others without a name get their label from the screen: see [`with_labels`].
pub fn name_cloud_answer(summary: Summary, speakers: &[Speaker], lang: Lang) -> Summary {
    let mut speakers = with_labels(named(speakers, lang), speakers);
    for speaker in &mut speakers {
        if speaker.id == SELF_SPEAKER_ID {
            speaker.id = CLOUD_SELF.into();
        }
    }
    put_names_in(summary, &speakers)
}

/// The answer of a model that got labels for `speakers`, with their names.
pub fn put_names_in(mut summary: Summary, speakers: &[Speaker]) -> Summary {
    for speaker in speakers {
        let Some(name) = speaker.display_name.as_deref() else {
            continue;
        };
        if let Some(content) = name_in_text(&summary.content, speaker, name) {
            summary.content = content;
        }
        for item in &mut summary.action_items {
            if let Some(text) = name_in_text(&item.text, speaker, name) {
                item.text = text;
            }
            let due = item.due.as_deref();
            if let Some(due) = due.and_then(|due| name_in_text(due, speaker, name)) {
                item.due = Some(due);
            }
            let owner = item.assignee.as_deref();
            if let Some(owner) = owner.and_then(|o| name_as_owner(o, speaker, name)) {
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

/// The text of minutes with `name` where the `speaker` had only a label. `None` when nothing
/// changes. The labels of the user are ordinary words, so only those that own a to-do are replaced: see
/// [`has_label`].
pub(crate) fn name_in_text(text: &str, speaker: &Speaker, name: &str) -> Option<String> {
    let out = if speaker.id == SELF_SPEAKER_ID {
        change_owners(text, |owner| own_name_as_owner(owner, name))
    } else {
        let named = name_for_label(text, speaker, name)?;
        if named == text {
            return None;
        }
        change_owners(&named, |owner| once(owner, name))
    };
    (out != text).then_some(out)
}

/// The same for the owner of a to-do.
pub(crate) fn name_as_owner(owner: &str, speaker: &Speaker, name: &str) -> Option<String> {
    if speaker.id == SELF_SPEAKER_ID {
        let out = own_name_as_owner(owner, name);
        return (out != owner).then_some(out);
    }
    let named = name_for_label(owner, speaker, name)?;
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
const OWNER_JOINS: [&str; 13] = [
    "、", ",", "，", ";", "；", "・", "/", "／", "&", "＆", "と", "and ", "or ",
];

/// What a team is called as the owner of a to-do.
const EVERYONE: [&str; 18] = [
    "全員",
    "参加者全員",
    "メンバー全員",
    "チーム全員",
    "皆",
    "皆さん",
    "皆様",
    "みんな",
    "みなさん",
    "Everyone",
    "Everybody",
    "All",
    "All members",
    "All participants",
    "All attendees",
    "Team",
    "The team",
    "Whole team",
];

/// What [`people`] calls all of them.
const EVERYONE_KEY: &str = "everyone";

const TITLES: [&str; 5] = ["さん", "くん", "ちゃん", "様", "氏"];

/// The people in the owner of a to-do whom other meetings can have too, each once: 「自分、田中」 has two.
/// The user is `self`, also by the name they have among the `speakers` of the recording, and 「全員」 is
/// `everyone`. A speaker without a name is left out, as 「話者2」 is somebody else in the next meeting.
pub(crate) fn people(owner: &str, speakers: &[Speaker]) -> Vec<String> {
    let known = Known::new(speakers);
    let mut people: Vec<String> = Vec::new();
    let mut add = |part: &str| {
        let name = match known.at(part) {
            Some((known, _)) => known.name,
            None => unknown_name(part.trim()),
        };
        let twice = |p: &String| person_key(p) == person_key(name);
        if !name.is_empty() && !is_speaker_number(name) && !people.iter().any(twice) {
            people.push(name.into());
        }
    };
    let mut rest = owner.trim_start();
    while let Some((at, end)) = known.next_join(rest) {
        add(&rest[..at]);
        rest = rest[end..].trim_start();
    }
    add(rest);
    people
}

/// The name of somebody who is no speaker: 「田中」 for 「田中さん（営業）」.
fn unknown_name(part: &str) -> &str {
    let is_team = |text: &str| EVERYONE.iter().any(|w| text.eq_ignore_ascii_case(w));
    if is_team(part) {
        return EVERYONE_KEY;
    }
    let role = part.find(['(', '（']).filter(|at| *at > 0);
    let name = part[..role.unwrap_or(part.len())].trim_end();
    // 「全員（田中以外）」 is not everyone.
    if is_team(name) {
        return part;
    }
    let plain = TITLES.iter().find_map(|t| name.strip_suffix(t));
    plain
        .filter(|n| !n.is_empty() && *n != "お客")
        .unwrap_or(name)
}

/// The names of the speakers of a recording, the longest first. No rule on characters can tell that
/// 「田中とさとう」 are two people and "Smith, John" is one.
struct Known<'a>(Vec<KnownName<'a>>);

struct KnownName<'a> {
    key: String,
    /// `self` for the user.
    name: &'a str,
}

impl<'a> Known<'a> {
    fn new(speakers: &'a [Speaker]) -> Self {
        let own = |s: &'a Speaker| Some((s, own_name(s)?.trim()));
        let named: Vec<_> = speakers.iter().filter_map(own).collect();
        let first = |name: &str| person_key(name.split_whitespace().next().unwrap_or_default());
        let mut names: Vec<_> = SELF_LABELS
            .iter()
            .map(|label| KnownName {
                key: person_key(label),
                name: SELF_LABELS[2],
            })
            .collect();
        for (speaker, name) in &named {
            let is_self = speaker.id == SELF_SPEAKER_ID;
            let mut add = |key: String| {
                let name = if is_self { SELF_LABELS[2] } else { *name };
                names.push(KnownName { key, name });
            };
            add(person_key(name));
            // The minutes often have only the 「佐藤」 of 「佐藤 花子」.
            let (key, name_key) = (first(name), person_key(name));
            let mut others = named.iter().filter(|(_, n)| person_key(n) != name_key);
            let is_initial = key.is_ascii() && key.len() < 2;
            if key != name_key && !is_initial && others.all(|(_, n)| first(n) != key) {
                add(key);
            }
        }
        names.sort_by_key(|k| (std::cmp::Reverse(k.key.len()), k.name != SELF_LABELS[2]));
        Self(names)
    }

    /// The speaker with whom `text` begins, in any spelling, and the length of the name there. "Kim" is not
    /// in "Kimberly".
    fn at(&self, text: &str) -> Option<(&KnownName<'a>, usize)> {
        let ends_at = |end: usize| {
            let after = &text[end..];
            let title = TITLES.iter().find_map(|t| after.strip_prefix(t));
            let after = title.unwrap_or(after);
            let next = after.trim_start();
            let ends = |join: &&str| {
                next.strip_prefix(*join).is_some_and(|rest| match *join {
                    // 「なお」 is not in 「なおと」.
                    "と" => !rest.trim().is_empty(),
                    "・" => {
                        parts_people(&text[..end], join, rest)
                            || self.at(rest.trim_start()).is_some()
                    }
                    "and " | "or " => after != next,
                    _ => true,
                })
            };
            next.is_empty() || next.starts_with(['(', '（']) || OWNER_JOINS.iter().any(ends)
        };
        let starts: Vec<(usize, String)> = text
            .char_indices()
            .map(|(at, c)| at + c.len_utf8())
            .map(|end| (end, person_key(&text[..end])))
            .collect();
        self.0.iter().find_map(|known| {
            let (end, _) = starts
                .iter()
                .find(|(end, key)| *key == known.key && ends_at(*end))?;
            Some((known, *end))
        })
    }

    /// Where the join after the first person of `text` starts and ends.
    fn next_join(&self, text: &str) -> Option<(usize, usize)> {
        let first = self.at(text).map_or(0, |(_, end)| end);
        let mut depth = 0_u32;
        for (at, c) in text[first..].char_indices() {
            match c {
                '(' | '（' => depth += 1,
                ')' | '）' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth > 0 {
                continue;
            }
            let (before, from) = text.split_at(first + at);
            let Some(join) = OWNER_JOINS.iter().find(|j| from.starts_with(**j)) else {
                continue;
            };
            let after = &from[join.len()..];
            let next_is_known = || self.at(after.trim_start()).is_some();
            let is_known = match *join {
                "と" => {
                    !before.trim().is_empty()
                        && !after.trim().is_empty()
                        && (first > 0 || next_is_known())
                }
                "・" => first > 0 && next_is_known(),
                _ => false,
            };
            if is_known || parts_people(before, join, after) {
                return Some((before.len(), before.len() + join.len()));
            }
        }
        None
    }
}

/// Whether `join` stands between two people and is no part of a name, as in 「さとう」, 「ジョン・スミス」 and
/// "Fernand Lee".
fn parts_people(before: &str, join: &str, after: &str) -> bool {
    let hiragana = |c: char| ('ぁ'..='ゖ').contains(&c);
    let katakana = |c: char| ('ァ'..='ヺ').contains(&c) || c == 'ー';
    match join {
        "と" => {
            (!before.ends_with(hiragana) || TITLES.iter().any(|t| before.ends_with(t)))
                && !before.trim().is_empty()
                && !after.trim().is_empty()
                && !after.starts_with(hiragana)
        }
        "・" => !(before.ends_with(katakana) && after.starts_with(katakana)),
        "and " | "or " => before.is_empty() || before.ends_with(char::is_whitespace),
        _ => true,
    }
}

/// 「話者2」, `Speaker 2`, 「相手2」 or `Guest 2`, also with more after it, or the 3 of 「話者2と3」.
fn is_speaker_number(name: &str) -> bool {
    let label = NUMBER_LABELS.iter().chain(&MEETING_LABELS);
    let mut numbers = label.filter_map(|l| name.strip_prefix(l));
    leading_number(name).is_some_and(|(_, after)| after.is_empty())
        || numbers.any(|rest| leading_number(rest).is_some())
}

/// 「自分、田中」 and "Me and Leo" have two owners. A label is one of them when nothing but a joining word or
/// a bracket stands next to it: 「自分の上司」, "Meg" and "self-service team" are others.
fn own_name_as_owner(owner: &str, name: &str) -> String {
    const JOINS: [&str; 13] = OWNER_JOINS;
    for label in SELF_LABELS {
        for (at, _) in owner.match_indices(label) {
            // 「自分」 in the name 「自分（佐藤）」, which is there already.
            let in_name = |(start, _)| start <= at && at + label.len() <= start + name.len();
            if owner.match_indices(name).any(in_name) {
                continue;
            }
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

/// Whether the text may still call the `speaker` by a label, also as a later one of 「話者2と3」.
pub(crate) fn has_label(text: &str, speaker: &Speaker) -> bool {
    let id = speaker.id.as_str();
    if id == SELF_SPEAKER_ID {
        let word = |label: &&str| replace_word(text, label, "") != text;
        return text.contains(SELF_LABELS[0]) || SELF_LABELS[1..].iter().any(word);
    }
    let Some((digits, number)) = id
        .strip_prefix('S')
        .and_then(|digits| Some((digits, digits.parse::<u32>().ok()?)))
    else {
        return false;
    };
    let in_group = |(i, _): (usize, char)| {
        let mut rest = after_label(&text[..i], &text[i..], &NUMBER_LABELS).unwrap_or_default();
        let mut range_from = None;
        while let Some((said, after)) = leading_number(rest) {
            let another = next_in_group(after);
            if another.is_none() && after.starts_with(['人', '名']) {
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
    let alone =
        |(i, _): (usize, char)| label_end(&text[..i], &text[i..], digits, speaker).is_some();
    text.char_indices().any(|at| alone(at) || in_group(at))
}

/// The number at the start of `text`, also in full-width digits, and what follows it.
fn leading_number(text: &str) -> Option<(u32, &str)> {
    let is_digit = |c: char| c.is_ascii_digit() || ('０'..='９').contains(&c);
    let after = text.trim_start_matches(is_digit);
    let digits = name_key(&text[..text.len() - after.len()]);
    Some((digits.parse().ok()?, after))
}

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
///
/// The label of a two-track meeting is one too, as the app writes it itself.
fn label_end<'a>(before: &str, from: &'a str, number: &str, speaker: &Speaker) -> Option<&'a str> {
    if let Some(after) = meeting_label(speaker).and_then(|label| from.strip_prefix(label)) {
        return (!counts_something(before, after)).then_some(after);
    }
    let wide: String = number
        .bytes()
        .filter_map(|b| char::from_u32(u32::from('０') + u32::from(b) - u32::from(b'0')))
        .collect();
    // "Speakers 2" has more than one number, so it is none.
    let label = after_label(before, from, &NUMBER_LABELS[..5])?;
    let after = label
        .strip_prefix(number)
        .or_else(|| label.strip_prefix(&wide))?;
    let longer = |c: char| c.is_numeric() || matches!(c, '人' | '名');
    (!after.starts_with(longer)).then_some(after)
}

/// Whether 「相手2」 between `before` and `after` can be no label but ordinary words, as in 「取引相手2社」,
/// 「相手2、3社」 and 「相手2〜3件」. The app keeps 「話者2」 there, so a later name finds every label.
fn counts_something(before: &str, after: &str) -> bool {
    let written = |c: char| c.is_alphabetic() && !('ぁ'..='ゖ').contains(&c);
    let has_unit = |after: &str| {
        if ["様", "氏", "側", "以外", "本人"]
            .iter()
            .any(|word| after.starts_with(word))
        {
            return false;
        }
        let mut chars = after.chars();
        let (first, second) = (chars.next(), chars.next());
        first.is_some_and(|c| written(c) || c.is_numeric() || matches!(c, 'つ' | '%' | '％'))
            || first == Some('か') && second.is_some_and(|c| "国月所年条店".contains(c))
            || first.is_some_and(|c| ".．:：/／".contains(c))
                && second.is_some_and(char::is_numeric)
    };
    // 「相手2、3日までに」 has a date after the comma.
    const DATES: [&str; 15] = [
        "日",
        "月",
        "年",
        "時",
        "分",
        "週",
        "営業日",
        "か月",
        "ヶ月",
        "カ月",
        "ヵ月",
        ":",
        "：",
        "/",
        "／",
    ];
    let more = trim_spaces(after).trim_start_matches(|c: char| "、，,・〜～~-–と".contains(c));
    let counts_more = more.len() < trim_spaces(after).len()
        && leading_number(trim_spaces(more)).is_some_and(|(_, unit)| {
            has_unit(unit) && !DATES.iter().any(|date| unit.starts_with(date))
        });
    before.ends_with(written) || before.ends_with("話し") || has_unit(after) || counts_more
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
        let written = |c: char| c.is_alphabetic() && !c.is_ascii() && !('ぁ'..='ゖ').contains(&c);
        time_or_date
            || after.starts_with('つ')
            || ["am", "pm", "a.m", "p.m"]
                .iter()
                .any(|u| word.starts_with(u))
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
        (!is_unit(after)).then_some((is_range, rest))
    })
}

/// Not over the end of a line: the next one can begin with "- 3 laptops".
fn trim_spaces(text: &str) -> &str {
    text.trim_start_matches([' ', '\t', '\u{3000}'])
}

/// Labels of several speakers in one stay: see [`next_in_group`]. So does a `name` that is there already,
/// because 「相手2（営業）」 has the label 「相手2」 in it.
fn name_for_label(text: &str, speaker: &Speaker, name: &str) -> Option<String> {
    let number = speaker.id.strip_prefix('S')?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // Not 「相手」, which is only the beginning of the label 「相手2」.
    let holds_label = has_label(name, speaker);
    while let Some(first) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix(name).filter(|_| holds_label) {
            out.push_str(name);
            rest = after;
            continue;
        }
        let alone = |after: &&str| {
            next_in_group(after).is_none()
                && (meeting_label(speaker) != Some(name) || !counts_something(&out, after))
        };
        if let Some(after) = label_end(&out, rest, number, speaker).filter(alone) {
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
    fn the_owner_of_a_to_do_is_parted_into_people() {
        for (owner, expected) in [
            ("Kim, Lee", &["Kim", "Lee"][..]),
            ("Kim and Lee", &["Kim", "Lee"]),
            ("Kim, Lee, and Sam", &["Kim", "Lee", "Sam"]),
            ("Kim & Kim", &["Kim"]),
            ("Me and Leo", &["self", "Leo"]),
            ("自分、田中", &["self", "田中"]),
            ("田中と佐藤", &["田中", "佐藤"]),
            ("田中さんと佐藤さん", &["田中", "佐藤"]),
            ("お客さん", &["お客さん"]),
            ("自分とさくら", &["self", "さくら"]),
            ("さくらと自分", &["さくら", "self"]),
            ("自分の上司", &["自分の上司"]),
            ("田中・佐藤", &["田中", "佐藤"]),
            ("田中（営業、東京）", &["田中"]),
            // The join is a part of the name.
            ("さとう", &["さとう"]),
            ("いとうまこと", &["いとうまこと"]),
            ("ジョン・スミス", &["ジョン・スミス"]),
            ("Fernand Lee", &["Fernand Lee"]),
            ("Victor Lee", &["Victor Lee"]),
            ("Meg", &["Meg"]),
            ("Kim; Lee；Sam", &["Kim", "Lee", "Sam"]),
            ("佐藤 花子、佐藤花子", &["佐藤 花子"]),
            ("自分（経理）", &["self"]),
            ("Me (Sales) and Leo", &["self", "Leo"]),
            ("全員", &["everyone"]),
            ("Everyone", &["everyone"]),
            ("チーム全員", &["everyone"]),
            ("All participants", &["everyone"]),
            ("全員（田中以外）", &["全員（田中以外）"]),
            ("営業部全員", &["営業部全員"]),
            // Another person in every recording.
            ("話者2", &[]),
            ("話者２と3", &[]),
            ("相手2、田中", &["田中"]),
            ("同席者3（営業）", &[]),
            ("Speaker 2 and Kim", &["Kim"]),
            ("Speakers 2 and 3", &[]),
            ("Guest 1", &[]),
            ("相手先", &["相手先"]),
            ("", &[]),
        ] {
            assert_eq!(people(owner, &[]), expected, "{owner}");
        }
    }

    #[test]
    fn the_names_of_the_speakers_decide_where_an_owner_ends() {
        let speaker = |id: &str, name: &str| Speaker {
            id: id.into(),
            label: "話者1".into(),
            display_name: Some(name.into()),
        };
        let speakers = [
            speaker(SELF_SPEAKER_ID, "佐藤 花子"),
            speaker("S1", "さとう"),
            speaker("S2", "Smith, John"),
            speaker("S3", "J・スミス"),
            speaker("S4", "Kim"),
        ];
        for (owner, expected) in [
            ("佐藤 花子", &["self"][..]),
            ("佐藤 花子（経理）、田中", &["self", "田中"]),
            ("田中とさとう", &["田中", "さとう"]),
            ("さとうと田中", &["さとう", "田中"]),
            ("さとうさんとまことさん", &["さとう", "まこと"]),
            ("Smith, John and Kim", &["Smith, John", "Kim"]),
            ("J・スミス・田中", &["J・スミス", "田中"]),
            ("Kim (Sales); Lee", &["Kim", "Lee"]),
            ("KIM and Leo", &["Kim", "Leo"]),
            ("佐藤花子と田中", &["self", "田中"]),
            ("佐藤　花子、Leo", &["self", "Leo"]),
            ("佐藤さん、Leo", &["self", "Leo"]),
            ("Kimberly", &["Kimberly"]),
            ("さとうみ", &["さとうみ"]),
        ] {
            assert_eq!(people(owner, &speakers), expected, "{owner}");
        }

        // A name inside a longer one, a family name of two speakers, and a voice named 「自分」.
        let speakers = [
            speaker("S1", "なお"),
            speaker("S2", "スミス"),
            speaker("S3", "佐藤 花子"),
            speaker("S4", "佐藤 一郎"),
            speaker("S5", "自分"),
        ];
        for (owner, expected) in [
            ("なおと", &["なおと"][..]),
            ("なおと田中", &["なお", "田中"]),
            ("ジョン・スミス", &["ジョン・スミス"]),
            ("スミス・ジョン", &["スミス・ジョン"]),
            ("スミス・なお", &["スミス", "なお"]),
            ("佐藤", &["佐藤"]),
            ("自分", &["self"]),
        ] {
            assert_eq!(people(owner, &speakers), expected, "{owner}");
        }
    }

    #[test]
    fn a_name_takes_the_place_of_its_label_only() {
        let named = |text: &str| name_in_text(text, &speaker("S2", None), "田中");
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
            assert_eq!(
                name_as_owner(owner, &speaker("S3", None), "田中").as_deref(),
                Some(want)
            );
        }
        assert_eq!(
            name_in_text(
                "田中と話者3が話す\n- 送る（担当: 田中、話者3、期限: 5日）",
                &speaker("S3", None),
                "田中"
            )
            .as_deref(),
            Some("田中と田中が話す\n- 送る（担当: 田中、期限: 5日）")
        );
    }

    #[test]
    fn the_users_own_name_goes_to_their_to_dos() {
        let named = |text: &str| name_in_text(text, &speaker("self", None), "佐藤");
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
        assert_eq!(
            name_as_owner("Me", &speaker("self", None), "佐藤").as_deref(),
            Some("佐藤")
        );
        assert_eq!(name_as_owner("Meg", &speaker("self", None), "佐藤"), None);
        assert_eq!(
            name_as_owner("自分、田中", &speaker("self", None), "佐藤").as_deref(),
            Some("佐藤、田中")
        );
        assert_eq!(
            name_as_owner("話者2", &speaker("S2", None), "田中").as_deref(),
            Some("田中")
        );
        assert!(
            has_label("自分が送る", &speaker("self", None))
                && has_label("Me and Mia", &speaker("self", None))
        );
        assert!(!has_label(
            "Meg uses the self-service portal",
            &speaker("self", None)
        ));
        assert!(
            has_label("話者2と3が送る", &speaker("S2", None))
                && !has_label("話者2人で送る", &speaker("S2", None))
        );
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
            assert_eq!(
                name_as_owner(owner, &speaker("self", None), "佐藤").as_deref(),
                want
            );
        }
        for text in [
            "話者 2と3が送る",
            "話者２と３",
            "SPEAKER 2 and 3",
            "話者2〜4",
            "Speaker 2-4",
        ] {
            assert!(has_label(text, &speaker("S3", None)), "{text}");
        }
        assert!(!has_label(
            "Test loudspeakers 2 and 3",
            &speaker("S3", None)
        ));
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
            name_in_text("（担当: 自分）", &speaker("self", None), "自分（佐藤）").as_deref(),
            Some("（担当: 自分（佐藤））")
        );
        assert_eq!(
            name_in_text(
                "（担当: 自分（佐藤））",
                &speaker("self", None),
                "自分（佐藤）"
            ),
            None
        );
        assert_eq!(
            name_as_owner("田中・自分", &speaker("self", None), "田中・自分"),
            None
        );
        // A name that is the beginning of its label.
        assert_eq!(
            name_as_owner("Me", &speaker("self", None), "M").as_deref(),
            Some("M")
        );
        let guest = Speaker {
            label: "相手2".into(),
            ..speaker("S2", None)
        };
        assert_eq!(
            name_in_text("相手2が送る（担当: 相手2）", &guest, "相手").as_deref(),
            Some("相手が送る（担当: 相手）")
        );
        assert!(!has_label("話者2、3つの案を出す", &speaker("S3", None)));
        assert!(
            !has_label("話者2と4", &speaker("S3", None))
                && !has_label("話者2〜4", &speaker("S5", None))
        );
        assert!(
            has_label("話者2と3が送る", &speaker("S3", None))
                && has_label("Speakers 2 and 3", &speaker("S3", None))
        );
        assert!(
            !has_label("話者2、3日まで", &speaker("S3", None))
                && !has_label("話者23", &speaker("S3", None))
        );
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
    fn a_speaker_without_a_name_is_called_as_on_the_screen() {
        let with_label = |id: &str, label: &str, name: Option<&str>| Speaker {
            label: label.into(),
            ..speaker(id, name)
        };
        let speakers = [
            with_label("self", "あなた", None),
            with_label("S1", "相手1", None),
            with_label("S2", "相手2", Some("田中")),
            with_label("S3", "同席者3", None),
            // An in-person meeting, and a label whose number is not that of the prompt.
            with_label("S4", "話者4", None),
            with_label("S5", "相手9", None),
        ];
        let answer = |content: &str| Summary {
            template_id: "minutes".into(),
            content: content.into(),
            action_items: vec![crate::schemas::ActionItem {
                text: "話者3が送る".into(),
                assignee: Some("話者 1、話者3".into()),
                due: None,
                done: false,
            }],
            stale: false,
        };
        let (prompt, later) = names_for_prompt(&speakers, Lang::Ja);
        assert_eq!(prompt[1].display_name, None);
        assert_eq!(prompt[2].display_name.as_deref(), Some("田中"));
        let said = "話者 1と田中が話す。話者3、話者4、話者5\n- 送る（担当: 話者1,3）";
        let shown = put_names_in(answer(said), &later);
        assert_eq!(
            shown.content,
            "相手1と田中が話す。同席者3、話者4、話者5\n- 送る（担当: 相手1,同席者3）"
        );
        assert_eq!(shown.action_items[0].text, "同席者3が送る");
        let owner = shown.action_items[0].assignee.as_deref();
        assert_eq!(owner, Some("相手1、同席者3"));

        let cloud = name_cloud_answer(answer("話者0、話者1、話者2、話者3"), &speakers, Lang::Ja);
        assert_eq!(cloud.content, "自分、相手1、田中、同席者3");
    }

    #[test]
    fn a_later_name_takes_the_place_of_a_label_from_the_screen() {
        let with_label = |label: &str| Speaker {
            label: label.into(),
            ..speaker("S2", None)
        };
        for (label, text, want) in [
            (
                "相手2",
                "相手2が送る（担当: 相手2）",
                "田中が送る（担当: 田中）",
            ),
            ("相手2", "相手2、3日までに送る", "田中、3日までに送る"),
            ("相手2", "相手2さんと相手1", "田中さんと相手1"),
            ("相手2", "話者2と相手2", "話者2と田中"),
            ("同席者2", "- 00:10 同席者2の提案", "- 00:10 田中の提案"),
            ("Guest 2", "Guest 2's draft", "田中's draft"),
            ("In-room 2", "(owner: In-room 2)", "(owner: 田中)"),
            ("相手2", "相手2様に送る", "田中様に送る"),
            ("相手2", "相手2側の案", "田中側の案"),
            (
                "相手2",
                "相手2、3営業日以内に送る",
                "田中、3営業日以内に送る",
            ),
        ] {
            let person = with_label(label);
            let named = name_in_text(text, &person, "田中");
            let want = want.replace("話者2", "田中");
            assert_eq!(named.as_deref(), Some(want.as_str()), "{text}");
            assert!(has_label(text, &person), "{text}");
        }
        // Ordinary words, and labels that this speaker does not have.
        for text in [
            "相手2人と話す",
            "相手2社に送る",
            "相手2件",
            "相手2つ",
            "相手2か国",
            "相手2、3社に頼む",
            "相手2〜3社に頼む",
            "取引相手2に送る",
            "対戦相手2組を決める",
            "相手20",
            "相手2.5倍",
            "同席者2が送る",
            "Guest 2 rooms",
        ] {
            let person = with_label("相手2");
            assert_eq!(name_in_text(text, &person, "田中"), None, "{text}");
            assert!(!has_label(text, &person), "{text}");
        }
        assert_eq!(
            name_in_text("相手2が送る", &speaker("S2", None), "田中"),
            None
        );
        let person = with_label("Guest 2");
        assert_eq!(name_in_text("Guest 20, our guest 2", &person, "Leo"), None);
    }

    #[test]
    fn a_label_of_the_screen_is_nothing_that_was_said() {
        let speakers = [Speaker {
            label: "相手2".into(),
            ..speaker("S2", None)
        }];
        let left = without_meeting_labels("相手2が相手2社に送る", &speakers);
        assert_eq!(left, " が相手2社に送る");
        for (text, want) in [
            ("話者2に送る", "相手2に送る"),
            ("話者2か田中が送る", "相手2か田中が送る"),
            ("話者2様に送る", "相手2様に送る"),
            // A label that a later name would not find again.
            ("営業担当話者2", "営業担当話者2"),
            ("話者2チームで送る", "話者2チームで送る"),
        ] {
            assert_eq!(text_with_labels(text, &speakers), want);
            assert!(has_label(want, &speakers[0]));
        }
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
