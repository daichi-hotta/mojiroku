//! The names of the speakers in minutes (ADR-0082): which ones a model on this computer reads, and how a
//! name takes the place of a label in minutes that exist already.
use crate::lang::Lang;
use crate::merge::SELF_SPEAKER_ID;
use crate::schemas::{Speaker, Summary};

/// What the user is called in the minutes without a name: by a local model, and `self` by a cloud AI.
const SELF_LABELS: [&str; 3] = ["自分", "Me", "self"];

/// The speakers as a local model gets them, and those whose name it cannot write. Its Japanese output has
/// no characters outside Windows-31J (ADR-0043), so 「张伟」 stays a number in the prompt and goes into the
/// answer with [`put_names_in`].
pub fn names_for_prompt(speakers: &[Speaker], lang: Lang) -> (Vec<Speaker>, Vec<Speaker>) {
    let unwritable = |s: &&Speaker| {
        let name = s.display_name.as_deref().unwrap_or_default();
        lang == Lang::Ja && encoding_rs::SHIFT_JIS.encode(name).2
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
            let owner = item.assignee.as_deref();
            if let Some(owner) = owner.and_then(|o| name_as_owner(o, &speaker.id, name)) {
                item.assignee = Some(owner);
            }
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
/// changes. The user's own label is an ordinary word, so only the one that owns a to-do is replaced:
/// see [`has_own_label`].
pub(crate) fn name_in_text(text: &str, id: &str, name: &str) -> Option<String> {
    let out = if id == SELF_SPEAKER_ID {
        own_name_in_text(text, name)
    } else {
        name_for_number(text, id.strip_prefix('S')?, name)?
    };
    (out != text).then_some(out)
}

/// The same for the owner of a to-do.
pub(crate) fn name_as_owner(owner: &str, id: &str, name: &str) -> Option<String> {
    if id == SELF_SPEAKER_ID && SELF_LABELS.contains(&owner.trim()) {
        return Some(name.into());
    }
    name_in_text(owner, id, name)
}

fn own_name_in_text(text: &str, name: &str) -> String {
    let mut out = text.to_string();
    for key in ["担当：", "担当: ", "担当:", "owner: "] {
        for label in SELF_LABELS {
            let owner = format!("{key}{label}");
            let mut from = 0;
            while let Some(at) = out[from..].find(&owner).map(|at| from + at) {
                let end = at + owner.len();
                from = end;
                if !out[end..].starts_with(char::is_alphanumeric) {
                    out.replace_range(at + key.len()..end, name);
                    from = at + key.len() + name.len();
                }
            }
        }
    }
    out
}

/// Whether the text may call the user by a label.
pub(crate) fn has_own_label(text: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '-';
    text.contains(SELF_LABELS[0])
        || text
            .split(|c| !part(c))
            .any(|word| SELF_LABELS[1..].contains(&word))
}

/// 「話者2人」 is a number of people, and 「話者2と3」 and `Speaker 2-4` name several speakers, so
/// they stay. The 3 of 「話者2、3日まで」 has a unit and is no speaker.
fn name_for_number(text: &str, number: &str, name: &str) -> Option<String> {
    const JOINS: [&str; 15] = [
        "と", "、", "・", "，", ",", "&", "and ", "or ", "〜", "～", "~", "-", "–", "/", "／",
    ];
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let another = |rest: &str| {
        let rest = rest.trim_start();
        let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let unit = |c: char| c.is_alphabetic() && !c.is_ascii() && !('ぁ'..='ゖ').contains(&c);
        after.len() < rest.len() && !after.starts_with(unit)
    };
    let stays = |rest: &str| {
        let join = |join: &&str| rest.trim_start().strip_prefix(*join).is_some_and(another);
        rest.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '人' | '名'))
            || JOINS.iter().any(join)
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
    Some(out)
}

/// Whether minutes may call somebody by `name`, or by a part of it. The model often writes only the
/// family name. Where that ends in 「佐藤花子」 cannot be told, so its first character is enough:
/// a notice too many costs less than a wrong name without one.
pub(crate) fn may_have_name(text: &str, name: &str) -> bool {
    let latin = |part: &str| part.chars().all(|c| c < '\u{250}');
    name.split_whitespace()
        .any(|part| match part.chars().next() {
            Some(_) if latin(part) => part.chars().count() > 1 && text.contains(part),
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
            "Speakers 2, 3",
            "話者1",
            "会話の話",
        ] {
            assert_eq!(named(text), None, "{text}");
        }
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
        assert_eq!(name_as_owner("Me", "self", "佐藤").as_deref(), Some("佐藤"));
        assert_eq!(name_as_owner("Meg", "self", "佐藤"), None);
        assert_eq!(
            name_as_owner("話者2", "S2", "田中").as_deref(),
            Some("田中")
        );
        assert!(has_own_label("自分が送る") && has_own_label("Me and Mia"));
        assert!(!has_own_label("Meg uses the self-service portal"));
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
        ] {
            assert!(may_have_name(text, name), "{name}");
        }
        assert!(!may_have_name("A plan for Jo", "J Smith"));
        assert!(!may_have_name("担当: 田中", "佐藤花子"));
    }

    #[test]
    fn a_name_that_the_model_cannot_write_goes_into_its_answer() {
        let speakers = [speaker("S1", Some("张伟")), speaker("S2", Some("髙橋"))];
        let (prompt, later) = names_for_prompt(&speakers, Lang::Ja);
        assert_eq!(prompt[0].display_name, None);
        assert_eq!(prompt[1].display_name.as_deref(), Some("髙橋"));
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
