//! Read Google Calendar events from a private iCal URL.
//!
//! Treat the URL like a Slack webhook credential.
//!
//! This module handles fetching and the public API,
//!   including the Calendar API v3 path.
//! The ical submodule parses feeds and expands recurrence rules.
//!
//! Google basic.ics represents recurring events with a single VEVENT and RRULE plus EXDATE and
//!   RECURRENCE-ID. Expand these to show upcoming weekly events.
//! Expand using local wall time with NaiveDateTime.
//!   A weekly 15:00 event stays at 15:00 through daylight saving changes.
//! Compare and sort on a single local timeline.
//!   Convert UTC using the offset supplied with now.
//!
//! Support DAILY and WEEKLY with INTERVAL, BYDAY, COUNT, UNTIL and EXDATE. For MONTHLY and YEARLY,
//!   show only the master when it falls in range.
//! Treat TZID wall time as local.

use crate::error::{CoreError, Result};
use chrono::{DateTime, Duration, FixedOffset};
use serde::Serialize;
use std::io::Read;

/// Saved prompt choices for recurring events.
pub mod choices;
/// Pure iCalendar parsing and recurrence expansion.
mod ical;
/// Pure rules that tell meetings from other events.
mod kind;

pub use kind::EventKind;

/// Required private calendar URL prefix.
const ICAL_URL_PREFIX: &str = "https://calendar.google.com/calendar/ical/";
/// Bound the full request to avoid indefinite stalls.
const HTTP_TIMEOUT_SECS: u64 = 30;
/// Limit response bytes to avoid exhausting memory on large feeds.
const MAX_FEED_BYTES: u64 = 24 * 1024 * 1024;
/// Local wall time without an offset for the frontend.
const WALL_FMT: &str = "%Y-%m-%dT%H:%M:%S";

/// Title of an event without one. It must not become the title of a recording.
pub const UNTITLED: &str = "(無題)";

/// Default lookahead in days from today.
pub const DEFAULT_WINDOW_DAYS: i64 = 14;
/// Default result limit.
pub const DEFAULT_MAX_EVENTS: usize = 20;
/// Most guest names an event passes on, as many as a recording keeps.
const MAX_GUESTS: usize = 30;

/// One event occurrence for the frontend.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CalendarEvent {
    /// Stable React key based on UID and occurrence time.
    pub id: String,
    /// Unescaped SUMMARY.
    pub title: String,
    /// Local start time.
    pub start: String,
    /// Local end time if DTEND exists.
    pub end: Option<String>,
    /// Optional LOCATION.
    pub location: Option<String>,
    /// Whether to prompt for recording, and how the meeting is held.
    pub kind: EventKind,
    /// The user declined, or it is focus time or out of office. It must not name a recording. An
    /// iCal feed does not tell focus time and out of office from other events, and a declined one
    /// only in the feed of the user's own calendar.
    #[serde(skip)]
    pub absent: bool,
    /// Recurring series ID, absent for an event that happens once. An event made in Google
    /// Calendar has the same ID from both sources, an invitation from another calendar does not.
    pub series: Option<String>,
    /// Names of the invited people, as suggestions for the participants of a recording. Only in
    /// memory: the user, rooms, groups, declined guests and mail addresses are left out. Two
    /// limits: the feed of a secondary or shared calendar does not know the user, who stays in,
    /// and a mailing group that Google returns like a person (`eng@company.com`) stays in too.
    pub guests: Vec<String>,
}

/// Fetch events from a private calendar URL.
pub struct CalendarFeed {
    /// Private Google iCal URL.
    pub ical_url: String,
}

impl CalendarFeed {
    /// List events from now through the lookahead window.
    pub fn fetch_upcoming(
        &self,
        now: DateTime<FixedOffset>,
        window_days: i64,
        max: usize,
    ) -> Result<Vec<CalendarEvent>> {
        let text = fetch_ics(&self.ical_url)?;
        let owner = feed_owner(&self.ical_url);
        Ok(ical::parse_and_expand(&text, &owner, now, window_days, max))
    }
}

/// The address in a private feed URL (`…/ical/me%40example.com/private-…/basic.ics`), which is how
/// the feed names the user among the attendees. Empty for the feed of a secondary or shared
/// calendar, whose address is not the user's.
fn feed_owner(url: &str) -> String {
    let path = url.trim().strip_prefix(ICAL_URL_PREFIX).unwrap_or_default();
    let segment = path.split('/').next().unwrap_or_default();
    let address = segment
        .to_ascii_lowercase()
        .replace("%40", "@")
        .replace("%2b", "+");
    if address.contains('@') && kind::is_person(&address) {
        address
    } else {
        String::new()
    }
}

/// At most 30 names in order, keeping only those `clean_participants` accepts and dropping repeats.
fn guest_names(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if out.len() >= MAX_GUESTS {
            break;
        }
        let mut next = out.clone();
        next.push(name);
        if let Ok(cleaned) = crate::store::clean_participants(&next) {
            out = cleaned;
        }
    }
    out
}

/// `displayName` of the Calendar API attendees other than the user, resources and declined ones.
fn google_guests(item: &serde_json::Value) -> Vec<String> {
    let attendees = item.get("attendees").and_then(|v| v.as_array());
    let flag = |a: &serde_json::Value, k: &str| a.get(k).and_then(|v| v.as_bool()) == Some(true);
    guest_names(
        attendees
            .into_iter()
            .flatten()
            .filter(|a| {
                !flag(a, "self")
                    && !flag(a, "resource")
                    && a.get("responseStatus").and_then(|v| v.as_str()) != Some("declined")
                    && a["email"].as_str().is_none_or(kind::is_person)
            })
            .filter_map(|a| a.get("displayName").and_then(|v| v.as_str()))
            .map(str::to_string),
    )
}

/// Fetch with OAuth via Calendar API v3.
pub fn fetch_calendar_api(
    access_token: &str,
    now: DateTime<FixedOffset>,
    window_days: i64,
    max: usize,
) -> Result<Vec<CalendarEvent>> {
    let time_min = now.to_rfc3339();
    let time_max = (now + Duration::days(window_days)).to_rfc3339();
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build();
    let resp = agent
        .get("https://www.googleapis.com/calendar/v3/calendars/primary/events")
        .query("timeMin", &time_min)
        .query("timeMax", &time_max)
        .query("singleEvents", "true")
        .query("orderBy", "startTime")
        .query("maxResults", &max.to_string())
        .set("Authorization", &format!("Bearer {access_token}"))
        .call();
    let resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::Status(401, _)) => {
            return Err(CoreError::Calendar(
                "Google の認証が切れました。再連携してください。".to_string(),
            ))
        }
        Err(_) => {
            return Err(CoreError::Calendar(
                "Google カレンダーの取得に失敗しました".to_string(),
            ))
        }
    };
    let json: serde_json::Value = resp
        .into_json()
        .map_err(|_| CoreError::Calendar("Calendar API 応答の解析に失敗しました".to_string()))?;
    parse_api_items(&json, now, max)
}

/// Convert the items of a Calendar API v3 events list.
fn parse_api_items(
    json: &serde_json::Value,
    now: DateTime<FixedOffset>,
    max: usize,
) -> Result<Vec<CalendarEvent>> {
    let mut out = Vec::new();
    let items = json.get("items").and_then(|v| v.as_array());
    for item in items.into_iter().flatten() {
        // Exclude all-day events with only start.date.
        let start_raw = match item.pointer("/start/dateTime").and_then(|v| v.as_str()) {
            Some(s) => s,
            None => continue,
        };
        let start = to_local_wall(start_raw, now)?;
        let end = item
            .pointer("/end/dateTime")
            .and_then(|v| v.as_str())
            .and_then(|s| to_local_wall(s, now).ok());
        let title = item
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or(UNTITLED)
            .to_string();
        let location = item
            .get("location")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let id = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| start.clone());
        let signals = kind::from_google(item);
        out.push(CalendarEvent {
            id,
            title,
            start,
            end,
            location,
            kind: kind::classify(&signals),
            absent: signals.absent(),
            series: item
                .get("recurringEventId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            guests: google_guests(item),
        });
        if out.len() >= max {
            break;
        }
    }
    Ok(out)
}

/// Convert RFC 3339 timestamps to the local offset from now.
fn to_local_wall(rfc3339: &str, now: DateTime<FixedOffset>) -> Result<String> {
    let dt = DateTime::parse_from_rfc3339(rfc3339)
        .map_err(|_| CoreError::Calendar("予定日時の解析に失敗しました".to_string()))?;
    let local = dt.with_timezone(now.offset());
    Ok(local.naive_local().format(WALL_FMT).to_string())
}

/// Validate the URL and fetch the iCal body.
fn fetch_ics(url: &str) -> Result<String> {
    let url = validate_url(url)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build();
    let resp = agent.get(&url).call().map_err(cal_err)?;
    let mut body = String::new();
    resp.into_reader()
        .take(MAX_FEED_BYTES)
        .read_to_string(&mut body)
        .map_err(|_| CoreError::Calendar("iCal の読み込みに失敗しました".to_string()))?;
    // Avoid treating HTML error pages as empty calendars.
    if !body.contains("BEGIN:VCALENDAR") {
        return Err(CoreError::Calendar(
            "iCal フィードとして解釈できませんでした（URL を再取得してください）".to_string(),
        ));
    }
    Ok(body)
}

/// Validate and trim the Google Calendar URL.
fn validate_url(raw: &str) -> Result<String> {
    let s = raw.trim();
    if !s.starts_with(ICAL_URL_PREFIX) {
        return Err(CoreError::Calendar(format!(
            "iCal URL の形式が不正です（{ICAL_URL_PREFIX}… で始まる限定公開 URL を貼ってください）。設定はカレンダーの「設定 → カレンダーを統合 → iCal 形式の限定公開 URL」。"
        )));
    }
    Ok(s.to_string())
}

/// Expose only HTTP status hints or transport kinds. URLs and even HTML error bodies can contain
/// secret tokens.
fn cal_err(e: ureq::Error) -> CoreError {
    match e {
        ureq::Error::Status(code, _resp) => {
            let hint = match code {
                401 | 403 => {
                    "（URL が無効か限定公開設定が変更された可能性。URL を再取得してください）"
                }
                404 => "（カレンダーが見つかりません。URL を再取得してください）",
                _ => "",
            };
            CoreError::Calendar(format!("iCal 取得に失敗しました {code}{hint}"))
        }
        other => CoreError::Calendar(format!("iCal 取得 通信エラー: {}", other.kind())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_url_rejects_non_google() {
        assert!(validate_url("https://evil.example.com/x.ics").is_err());
        assert!(validate_url("  ").is_err());
        assert!(validate_url(
            "https://calendar.google.com/calendar/ical/me%40x.com/private-abc/basic.ics"
        )
        .is_ok());
    }

    #[test]
    fn feed_owner_is_the_address_in_the_url() {
        let url = |a: &str| format!("{ICAL_URL_PREFIX}{a}/private-abc/basic.ics");
        assert_eq!(feed_owner(&url("Me%40x.com")), "me@x.com");
        assert_eq!(feed_owner(&url("me%2Bwork%40x.com")), "me+work@x.com");
        assert_eq!(feed_owner(&url("me@x.com")), "me@x.com");
        assert_eq!(feed_owner(&url("c1%40group.calendar.google.com")), "");
        assert_eq!(feed_owner("https://example.com/a.ics"), "");
    }

    #[test]
    fn api_items_get_kind_and_series() {
        // Each item carries the expected kind in "want", which the parser ignores.
        let cases = serde_json::json!([
            {"want": "none", "summary": "集中", "eventType": "focusTime", "hangoutLink": "h"},
            {"want": "none", "hangoutLink": "h",
             "attendees": [{"self": true, "responseStatus": "declined"}, {"email": "a@x"}]},
            {"want": "online", "conferenceData": {"entryPoints": [{"entryPointType": "video"}]}},
            {"want": "online", "hangoutLink": "https://meet.google.com/a"},
            {"want": "online", "location": "https://x.Zoom.us/j/1"},
            {"want": "online", "description": "Join https://teams.live.com/meet/1"},
            {"want": "online", "summary": "定例", "eventType": "default",
             "attendees": [{"email": "a@x"}], "location": "https://webex.com/m"},
            {"want": "in_person", "attendees": [{"self": true}, {"email": "a@x"}]},
            {"want": "in_person", "summary": "Team Meeting"},
            {"want": "in_person", "organizer": {"email": "a@x"}, "attendees": [{"self": true}]},
            {"want": "in_person", "organizer": {"self": true}, "attendeesOmitted": true},
            {"want": "none", "summary": "美容院",
             "attendees": [{"self": true}, {"email": "room@x", "resource": true}]},
            {"want": "none", "summary": "歯医者",
             "attendees": [{"self": true}, {"email": "team@group.calendar.google.com"}]},
            {"want": "none", "summary": "講義", "location": "301 室",
             "organizer": {"email": "a@x"}},
            {"want": "none", "summary": "講義", "attendees": [{"self": true}],
             "organizer": {"email": "unknownorganizer@calendar.google.com"}}
        ]);
        let now = DateTime::parse_from_rfc3339("2026-01-15T00:00:00+09:00").unwrap();
        for (i, case) in cases.as_array().unwrap().iter().enumerate() {
            let mut item = case.clone();
            item["start"] = serde_json::json!({"dateTime": "2026-01-15T10:00:00+09:00"});
            if i == 0 {
                item["recurringEventId"] = "s1".into();
            }
            let ev = parse_api_items(&serde_json::json!({ "items": [item] }), now, 20).unwrap();
            assert_eq!(
                serde_json::to_value(ev[0].kind).unwrap(),
                case["want"],
                "{i}"
            );
            // Focus time and the declined invitation, but not a lecture.
            assert_eq!(ev[0].absent, i < 2, "{i}");
            assert_eq!(ev[0].series.as_deref(), (i == 0).then_some("s1"));
        }
    }

    #[test]
    fn api_guests_are_named_people_other_than_the_user() {
        let item = serde_json::json!({
            "start": {"dateTime": "2026-01-15T10:00:00+09:00"},
            "attendees": [
                {"email": "me@x", "displayName": "Me", "self": true},
                {"email": "b@x", "displayName": " 佐藤 "},
                {"email": "room@x", "displayName": "3F", "resource": true},
                {"email": "team@group.calendar.google.com", "displayName": "Team"},
                {"email": "c@x", "displayName": "Declined", "responseStatus": "declined"},
                {"email": "d@x"},
                {"email": "e@x", "displayName": "e@x"},
                {"email": "f@x", "displayName": "佐藤"},
                {"email": "g@x", "displayName": "Alice", "responseStatus": "tentative"},
                {"email": "h@x", "displayName": "長".repeat(51)}
            ]
        });
        let now = DateTime::parse_from_rfc3339("2026-01-15T00:00:00+09:00").unwrap();
        let ev = parse_api_items(&serde_json::json!({ "items": [item] }), now, 20).unwrap();
        assert_eq!(ev[0].guests, ["佐藤", "Alice"]);
        assert_eq!(ev[0].kind, EventKind::InPerson);
    }

    #[test]
    fn guest_names_stop_at_30() {
        let names = guest_names((0..40).map(|i| format!("Guest {i}")));
        assert_eq!(names.len(), 30);
        assert_eq!(names[29], "Guest 29");
    }
}
