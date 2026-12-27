//! Tell meetings from other events (#486).
//!
//! The first rule that fits decides. Callers read descriptions and attendee addresses only to
//! fill Signals and drop them afterwards; guest names stay with the event as suggestions (#518).

use icu_normalizer::ComposingNormalizerBorrowed;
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

/// Words in a title that mark a meeting, compared after NFKC and in lowercase.
const MEETING_WORDS: &[&str] = &[
    "会議",
    "ミーティング",
    "打ち合わせ",
    "打合せ",
    "打ち合せ",
    "打合わせ",
    "朝会",
    "夕会",
    "定例",
    "面談",
    "面接",
    "商談",
    "mtg",
    "meeting",
    "1on1",
    "1 on 1",
    "1-on-1",
    "interview",
    "standup",
    "stand-up",
];

/// Words that count only on their own: 11:15 holds "1:1", and "async" holds "sync".
const WHOLE_WORDS: &[&str] = &["1:1", "sync"];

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

impl Signals<'_> {
    /// Whether the user is not at an event, or it is none, as focus time.
    pub fn absent(&self) -> bool {
        self.other_type || self.declined
    }
}

/// Apply the rules in order.
pub(super) fn classify(s: &Signals) -> EventKind {
    if s.absent() {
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

/// Whether a title holds a meeting word, in full-width, half-width or capital letters too.
fn has_meeting_word(title: &str) -> bool {
    let nfkc = ComposingNormalizerBorrowed::new_nfkc();
    let title = nfkc.normalize(title).to_lowercase();
    let in_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    MEETING_WORDS.iter().any(|w| title.contains(w))
        || WHOLE_WORDS.iter().any(|w| {
            title.match_indices(w).any(|(i, _)| {
                !in_word(title[..i].chars().next_back())
                    && !in_word(title[i + w.len()..].chars().next())
            })
        })
}

/// Whether an address can be a person. Google gives its own addresses to calendars, rooms and the
/// unknown organizer of an imported event.
pub(super) fn is_person(address: &str) -> bool {
    !address.is_empty() && !address.ends_with("calendar.google.com")
}

/// Read one item of the Calendar API v3 events list.
pub(super) fn from_google(item: &serde_json::Value) -> Signals<'_> {
    let str_at = |p: &str| item.pointer(p).and_then(|v| v.as_str());
    let list = |p: &str| {
        item.pointer(p)
            .and_then(|v| v.as_array())
            .map(|a| a.as_slice())
    };
    let attendees = list("/attendees").unwrap_or_default();
    let entries = list("/conferenceData/entryPoints").unwrap_or_default();
    let flag = |a: &serde_json::Value, k: &str| a.get(k).and_then(|v| v.as_bool()) == Some(true);
    let person = |a: &serde_json::Value| a["email"].as_str().is_some_and(is_person);
    Signals {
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
        // An imported event can name an organizer although nobody is invited.
        guests: attendees
            .iter()
            .any(|a| person(a) && !flag(a, "self") && !flag(a, "resource"))
            || (!attendees.is_empty()
                && str_at("/organizer/email").is_some_and(is_person)
                && !item.get("organizer").is_some_and(|o| flag(o, "self")))
            || flag(item, "attendeesOmitted"),
    }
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
            ("ﾐｰﾃｨﾝｸﾞ", EventKind::InPerson),
            ("朝会", EventKind::InPerson),
            ("お打合わせ", EventKind::InPerson),
            ("佐藤さん 1 on 1", EventKind::InPerson),
            ("佐藤さんと1:1", EventKind::InPerson),
            ("Weekly sync", EventKind::InPerson),
            ("Read about async", EventKind::None),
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
