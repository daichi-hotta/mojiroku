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
    let title = s.title.to_lowercase();
    if s.guests || MEETING_WORDS.iter().any(|w| title.contains(w)) {
        return EventKind::InPerson;
    }
    EventKind::None
}

/// Classify one item of the Calendar API v3 events list.
pub(super) fn from_google(item: &serde_json::Value) -> EventKind {
    let str_at = |p: &str| item.pointer(p).and_then(|v| v.as_str());
    let attendees = item
        .get("attendees")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or_default();
    let flag = |a: &serde_json::Value, k: &str| a.get(k).and_then(|v| v.as_bool()) == Some(true);
    let entries = item
        .pointer("/conferenceData/entryPoints")
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or_default();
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
            .any(|a| !flag(a, "self") && !flag(a, "resource")),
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
