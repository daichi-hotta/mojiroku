//! Tell meetings from other events (#486).
//!
//! The first rule that fits decides. Callers read descriptions and attendees only to fill
//! Signals and drop them afterwards.

use serde::Serialize;

/// Whether an event is a meeting, and how it is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Online,
    InPerson,
    None,
}

/// Hosts of video meeting links.
const VIDEO_HOSTS: &[&str] = &[
    "zoom.us",
    "meet.google.com",
    "teams.microsoft.com",
    "teams.live.com",
    "webex.com",
];

/// Words in a title that mark a meeting, compared in lowercase.
const MEETING_WORDS: &[&str] = &[
    "会議",
    "ミーティング",
    "打ち合わせ",
    "打合せ",
    "定例",
    "面談",
    "面接",
    "商談",
    "mtg",
    "meeting",
    "1on1",
    "1:1",
    "interview",
    "standup",
    "stand-up",
];

/// What a calendar source knows about one event.
#[derive(Debug, Default)]
pub(super) struct Signals<'a> {
    pub title: &'a str,
    /// Not an ordinary event, such as focus time or out of office.
    pub other_type: bool,
    /// The user declined.
    pub declined: bool,
    /// A video conference entry point.
    pub video: bool,
    /// Location and description, searched for video links.
    pub texts: Vec<&'a str>,
    /// Someone besides the user and rooms attends.
    pub guests: bool,
}

/// Apply the rules in order.
pub(super) fn classify(s: &Signals) -> EventKind {
    if s.other_type || s.declined {
        return EventKind::None;
    }
    let link = s.texts.iter().any(|t| {
        let t = t.to_lowercase();
        VIDEO_HOSTS.iter().any(|h| t.contains(h))
    });
    if s.video || link {
        return EventKind::Online;
    }
    if s.guests || has_meeting_word(s.title) {
        return EventKind::InPerson;
    }
    EventKind::None
}

/// Whether a title holds a meeting word, after folding full-width ASCII as NFKC does.
fn has_meeting_word(title: &str) -> bool {
    let fold = |c: char| match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    };
    let t = title.chars().map(fold).collect::<String>().to_lowercase();
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    // 1:1 must not be part of a clock time such as 11:15.
    MEETING_WORDS.iter().any(|w| {
        t.match_indices(w).any(|(i, _)| {
            *w != "1:1" || !digit(t[..i].chars().last()) && !digit(t[i + 3..].chars().next())
        })
    })
}

/// Classify one item of the Calendar API v3 events list.
pub(super) fn from_google(item: &serde_json::Value) -> EventKind {
    let str_at = |p: &str| item.pointer(p).and_then(|v| v.as_str());
    let list = |p: &str| {
        item.pointer(p)
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
    };
    let attendees = list("/attendees").unwrap_or_default();
    let entries = list("/conferenceData/entryPoints").unwrap_or_default();
    let flag = |a: &serde_json::Value, k: &str| a.get(k).and_then(|v| v.as_bool()) == Some(true);
    let signals = Signals {
        title: str_at("/summary").unwrap_or(""),
        other_type: str_at("/eventType").is_some_and(|t| t != "default"),
        declined: attendees.iter().any(|a| {
            flag(a, "self") && a.get("responseStatus").and_then(|v| v.as_str()) == Some("declined")
        }),
        video: str_at("/hangoutLink").is_some()
            || entries
                .iter()
                .any(|e| e.get("entryPointType").and_then(|v| v.as_str()) == Some("video")),
        texts: [str_at("/location"), str_at("/description")]
            .into_iter()
            .flatten()
            .collect(),
        guests: attendees
            .iter()
            .any(|a| !flag(a, "self") && !flag(a, "resource"))
            || item.get("organizer").is_some_and(|o| !flag(o, "self"))
            || flag(item, "attendeesOmitted"),
    };
    classify(&signals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_words_ignore_case() {
        for (title, want) in [
            ("週次定例", EventKind::InPerson),
            ("Team MTG", EventKind::InPerson),
            ("Daily Stand-up", EventKind::InPerson),
            ("1:1 with manager", EventKind::InPerson),
            ("営業ＭＴＧ", EventKind::InPerson),
            ("１on１", EventKind::InPerson),
            ("歯医者 11:15", EventKind::None),
            ("美容院", EventKind::None),
            ("統計学 講義", EventKind::None),
        ] {
            let s = Signals {
                title,
                ..Default::default()
            };
            assert_eq!(classify(&s), want, "{title}");
        }
    }
}
