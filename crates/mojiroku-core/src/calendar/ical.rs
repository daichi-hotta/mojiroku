//! Parse iCalendar (RFC 5545) and expand recurrence rules.
//!
//! Keep parsing separate from fetching and the public API in mod.rs.
//!
//! Keep date and recurrence types internal.

use super::kind::{self, Signals};
use super::{CalendarEvent, UNTITLED, WALL_FMT};
use chrono::{
    DateTime, Datelike, Days, Duration, FixedOffset, NaiveDate, NaiveDateTime, Utc, Weekday,
};
use std::collections::{HashMap, HashSet};

/// Bound expansion for infinite rules and old daily events.
const MAX_RRULE_ITER: usize = 100_000;

// Internal parsing

/// Three forms of iCalendar date and time.
#[derive(Debug, Clone, PartialEq)]
enum DtValue {
    /// Exclude all-day events from the list.
    Date(NaiveDate),
    /// Treat floating and TZID values as local wall time.
    Floating(NaiveDateTime),
    /// Convert UTC values ending in Z with the supplied offset.
    Utc(NaiveDateTime),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    /// Show only the master for unsupported frequencies such as monthly or yearly.
    Other,
}

#[derive(Debug, Clone)]
struct RRule {
    freq: Freq,
    interval: i64,
    count: Option<u32>,
    until: Option<DtValue>,
    /// Weekly BYDAY weekdays. Ignore ordinals.
    byday: Vec<Weekday>,
}

#[derive(Debug, Clone, Default)]
struct RawEvent {
    uid: String,
    summary: String,
    location: Option<String>,
    /// Read only to find the kind.
    description: Option<String>,
    /// X-GOOGLE-CONFERENCE is present.
    conference: bool,
    /// Addresses of the organizer and the attendees that are not rooms, the user included,
    /// and whether each of them declined.
    people: HashMap<String, bool>,
    /// Somebody other than a room is an attendee.
    invited: bool,
    /// Address and `CN` of each individual attendee who did not decline, in order.
    guests: Vec<(String, String)>,
    start: Option<DtValue>,
    end: Option<DtValue>,
    rrule: Option<RRule>,
    exdates: Vec<DtValue>,
    /// Override one occurrence for this UID.
    recurrence_id: Option<DtValue>,
}

/// Unfold lines starting with a space or tab per RFC 5545.
fn unfold_lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix([' ', '\t']) {
            if let Some(last) = out.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        out.push(line.to_string());
    }
    out
}

/// Split a property into name, parameters and value.
fn split_property(line: &str) -> Option<(String, String, String)> {
    let mut in_quote = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quote = !in_quote,
            ':' if !in_quote => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    // Parameters follow the first semicolon.
    let (name, params) = match head.find(';') {
        Some(p) => (&head[..p], &head[p + 1..]),
        None => (head, ""),
    };
    Some((
        name.to_ascii_uppercase(),
        params.to_string(),
        value.to_string(),
    ))
}

/// Unescape iCalendar TEXT values.
fn unescape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse one date or date-time value.
fn parse_dt_value(value: &str) -> Option<DtValue> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    // All-day date (YYYYMMDD).
    if v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()) {
        return NaiveDate::parse_from_str(v, "%Y%m%d")
            .ok()
            .map(DtValue::Date);
    }
    if let Some(core) = v.strip_suffix('Z') {
        return NaiveDateTime::parse_from_str(core, "%Y%m%dT%H%M%S")
            .ok()
            .map(DtValue::Utc);
    }
    NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S")
        .ok()
        .map(DtValue::Floating)
}

/// Parse all comma-separated dates, including EXDATE lists.
fn parse_dt_list(value: &str) -> Vec<DtValue> {
    value.split(',').filter_map(parse_dt_value).collect()
}

fn parse_weekday(code: &str) -> Option<Weekday> {
    // Use the final two letters after any signed ordinal.
    let c = code.trim();
    let day = c.get(c.len().saturating_sub(2)..)?;
    match day.to_ascii_uppercase().as_str() {
        "MO" => Some(Weekday::Mon),
        "TU" => Some(Weekday::Tue),
        "WE" => Some(Weekday::Wed),
        "TH" => Some(Weekday::Thu),
        "FR" => Some(Weekday::Fri),
        "SA" => Some(Weekday::Sat),
        "SU" => Some(Weekday::Sun),
        _ => None,
    }
}

fn parse_rrule(value: &str) -> RRule {
    let mut freq = Freq::Other;
    let mut interval = 1i64;
    let mut count = None;
    let mut until = None;
    let mut byday = Vec::new();
    for part in value.split(';') {
        let (k, v) = match part.split_once('=') {
            Some(kv) => kv,
            None => continue,
        };
        match k.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = match v.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    _ => Freq::Other,
                }
            }
            "INTERVAL" => {
                interval = v
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .filter(|n| *n >= 1)
                    .unwrap_or(1)
            }
            "COUNT" => count = v.trim().parse::<u32>().ok(),
            "UNTIL" => until = parse_dt_value(v.trim()),
            "BYDAY" => byday = v.split(',').filter_map(parse_weekday).collect(),
            _ => {}
        }
    }
    RRule {
        freq,
        interval,
        count,
        until,
        byday,
    }
}

/// Extract VEVENT records.
fn parse_events(text: &str) -> Vec<RawEvent> {
    let mut events = Vec::new();
    let mut cur: Option<RawEvent> = None;
    // Track nested components such as VALARM.
    let mut sub_depth: u32 = 0;
    for line in unfold_lines(text) {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
            cur = Some(RawEvent::default());
            sub_depth = 0;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:VEVENT") {
            if let Some(ev) = cur.take() {
                events.push(ev);
            }
            sub_depth = 0;
            continue;
        }
        let ev = match cur.as_mut() {
            Some(ev) => ev,
            None => continue, // Skip components outside VEVENT
        };
        // Ignore nested components within VEVENT.
        let bytes = trimmed.as_bytes();
        if bytes
            .get(..6)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"BEGIN:"))
        {
            sub_depth += 1;
            continue;
        }
        if bytes
            .get(..4)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"END:"))
        {
            sub_depth = sub_depth.saturating_sub(1);
            continue;
        }
        if sub_depth > 0 {
            continue;
        }
        let (name, params, value) = match split_property(&line) {
            Some(t) => t,
            None => continue,
        };
        match name.as_str() {
            "UID" => ev.uid = value.trim().to_string(),
            "SUMMARY" => ev.summary = unescape_text(&value),
            "LOCATION" => ev.location = Some(unescape_text(&value)),
            "DESCRIPTION" => ev.description = Some(unescape_text(&value)),
            "X-GOOGLE-CONFERENCE" => ev.conference = true,
            "ATTENDEE" if kind::is_person(&address(&value)) => {
                let p = params.to_ascii_uppercase().replace('"', "");
                if !p.contains("CUTYPE=ROOM") && !p.contains("CUTYPE=RESOURCE") {
                    ev.invited = true;
                    ev.people
                        .insert(address(&value), p.contains("PARTSTAT=DECLINED"));
                }
                if param(&params, "CUTYPE").is_none_or(|v| v.eq_ignore_ascii_case("INDIVIDUAL"))
                    && !param(&params, "PARTSTAT")
                        .is_some_and(|v| v.eq_ignore_ascii_case("DECLINED"))
                {
                    if let Some(name) = param(&params, "CN") {
                        ev.guests.push((address(&value), name));
                    }
                }
            }
            "ORGANIZER" if kind::is_person(&address(&value)) => {
                ev.people.entry(address(&value)).or_insert(false);
            }
            "DTSTART" => ev.start = parse_dt_value(&value),
            "DTEND" => ev.end = parse_dt_value(&value),
            "RRULE" => ev.rrule = Some(parse_rrule(&value)),
            "EXDATE" => ev.exdates.extend(parse_dt_list(&value)),
            "RECURRENCE-ID" => ev.recurrence_id = parse_dt_value(&value),
            _ => {}
        }
    }
    events
}

/// The value of one property parameter without its quotes, `^` (RFC 6868) and `\` escapes.
fn param(params: &str, key: &str) -> Option<String> {
    let mut in_quote = false;
    let parts = params.split(|c| {
        if c == '"' {
            in_quote = !in_quote;
        }
        c == ';' && !in_quote
    });
    let raw = parts
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))?
        .1;
    let raw = raw.trim();
    let raw = raw
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '^' && c != '\\' {
            out.push(c);
            continue;
        }
        match (c, chars.next()) {
            ('^', Some('n')) | ('\\', Some('n' | 'N')) => out.push('\n'),
            ('^', Some('\'')) => out.push('"'),
            ('^', Some('^')) => out.push('^'),
            // RFC 6868 keeps a caret before any other character.
            ('^', next) => {
                out.push('^');
                out.extend(next);
            }
            (_, Some(other)) => out.push(other),
            (_, None) => {}
        }
    }
    Some(out)
}

/// `mailto:Me@x` as `me@x`.
fn address(value: &str) -> String {
    let v = value.trim().to_ascii_lowercase();
    v.strip_prefix("mailto:").unwrap_or(&v).to_string()
}

// Occurrence expansion

/// Convert to local wall time. Skip all-day dates.
fn to_local_naive(dt: &DtValue, offset: FixedOffset) -> Option<NaiveDateTime> {
    match dt {
        DtValue::Date(_) => None,
        DtValue::Floating(n) => Some(*n),
        DtValue::Utc(n) => Some(
            DateTime::<Utc>::from_naive_utc_and_offset(*n, Utc)
                .with_timezone(&offset)
                .naive_local(),
        ),
    }
}

/// Expand daily and weekly recurrences in local wall time.
fn expand_recurrence(
    rr: &RRule,
    start: NaiveDateTime,
    until: Option<NaiveDateTime>,
    window_end: NaiveDateTime,
    excluded: &HashSet<NaiveDateTime>,
) -> Vec<NaiveDateTime> {
    let mut out = Vec::new();
    let mut produced = 0u32;
    let mut iter = 0usize;
    let time = start.time();

    // Process one occurrence and report whether to continue.
    let emit = |occ: NaiveDateTime, out: &mut Vec<NaiveDateTime>, produced: &mut u32| -> bool {
        if occ < start {
            return true; // Days before DTSTART in week one do not count.
        }
        if let Some(c) = rr.count {
            if *produced >= c {
                return false;
            }
        }
        if let Some(u) = until {
            if occ > u {
                return false;
            }
        }
        *produced += 1;
        if occ > window_end {
            return false; // Later events also fall outside the window
        }
        if !excluded.contains(&occ) {
            out.push(occ);
        }
        true
    };

    match rr.freq {
        Freq::Daily => {
            let mut n: u64 = 0;
            loop {
                iter += 1;
                if iter > MAX_RRULE_ITER {
                    break;
                }
                let occ = match start.checked_add_days(Days::new(n)) {
                    Some(d) => d,
                    None => break,
                };
                if !emit(occ, &mut out, &mut produced) {
                    break;
                }
                n += rr.interval as u64;
            }
        }
        Freq::Weekly => {
            let mut bydays = if rr.byday.is_empty() {
                vec![start.weekday()]
            } else {
                rr.byday.clone()
            };
            bydays.sort_by_key(|w| w.num_days_from_monday());
            bydays.dedup();
            // Weeks start on Monday.
            let week0 = match start
                .date()
                .checked_sub_days(Days::new(start.weekday().num_days_from_monday() as u64))
            {
                Some(d) => d,
                None => return out,
            };
            let mut w: u64 = 0;
            'weeks: loop {
                iter += 1;
                if iter > MAX_RRULE_ITER {
                    break;
                }
                let monday = match week0.checked_add_days(Days::new(w * 7)) {
                    Some(d) => d,
                    None => break,
                };
                for wd in &bydays {
                    let date = match monday
                        .checked_add_days(Days::new(wd.num_days_from_monday() as u64))
                    {
                        Some(d) => d,
                        None => continue,
                    };
                    let occ = date.and_time(time);
                    if !emit(occ, &mut out, &mut produced) {
                        break 'weeks;
                    }
                }
                w += rr.interval as u64;
            }
        }
        Freq::Other => {}
    }
    out
}

/// Expand, filter, sort and limit events for display.
pub(super) fn parse_and_expand(
    text: &str,
    owner: &str,
    now: DateTime<FixedOffset>,
    window_days: i64,
    max: usize,
) -> Vec<CalendarEvent> {
    let now_naive = now.naive_local();
    let offset = *now.offset();
    let window_end = now_naive + Duration::days(window_days);
    let raws = parse_events(text);

    // Group overridden recurrence times by UID.
    let mut overrides: HashMap<String, HashSet<NaiveDateTime>> = HashMap::new();
    for r in &raws {
        if let (Some(rid), false) = (&r.recurrence_id, r.uid.is_empty()) {
            if let Some(n) = to_local_naive(rid, offset) {
                overrides.entry(r.uid.clone()).or_default().insert(n);
            }
        }
    }

    let mut out: Vec<CalendarEvent> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for r in &raws {
        let start_dt = match &r.start {
            Some(s) => s,
            None => continue,
        };
        // Skip all-day dates through to_local_naive.
        let start_local = match to_local_naive(start_dt, offset) {
            Some(n) => n,
            None => continue,
        };
        let end_local = r.end.as_ref().and_then(|e| to_local_naive(e, offset));
        let dur = end_local
            .map(|e| e - start_local)
            .filter(|d| *d > Duration::zero());

        let signals = Signals {
            title: &r.summary,
            declined: r.people.get(owner) == Some(&true),
            video: r.conference,
            texts: [r.location.as_deref(), r.description.as_deref()]
                .into_iter()
                .flatten()
                .collect(),
            // An organizer missing from the attendees, as with a hidden guest list, counts too,
            // but not on an imported event, which invites nobody.
            // Without the owner's address, one of two people is the user.
            guests: r.invited
                && if owner.is_empty() {
                    r.people.len() >= 2
                } else {
                    r.people.keys().any(|a| a != owner)
                },
            ..Default::default()
        };
        let kind = kind::classify(&signals);
        let guests = super::guest_names(
            r.guests
                .iter()
                .filter(|(a, _)| a != owner)
                .map(|(_, name)| name.clone()),
        );
        let recurring = r.rrule.is_some() || r.recurrence_id.is_some();
        // The Calendar API names a series by the UID without this ending.
        let id = r.uid.strip_suffix("@google.com").unwrap_or(&r.uid);
        let series = (recurring && !id.is_empty()).then(|| id.to_string());

        let starts: Vec<NaiveDateTime> = if r.recurrence_id.is_some() {
            // Treat the override as a single event at its new time.
            vec![start_local]
        } else if let Some(rr) = &r.rrule {
            match rr.freq {
                Freq::Daily | Freq::Weekly => {
                    let mut exset: HashSet<NaiveDateTime> = r
                        .exdates
                        .iter()
                        .filter_map(|e| to_local_naive(e, offset))
                        .collect();
                    if let Some(ov) = overrides.get(&r.uid) {
                        exset.extend(ov.iter().copied());
                    }
                    let until_local = rr.until.as_ref().and_then(|u| to_local_naive(u, offset));
                    expand_recurrence(rr, start_local, until_local, window_end, &exset)
                }
                // Show unsupported frequencies once if the master is in range.
                Freq::Other => vec![start_local],
            }
        } else {
            vec![start_local]
        };

        for occ in starts {
            let occ_end = match dur {
                Some(d) => occ + d,
                None => occ + Duration::hours(1), // Default for filtering only
            };
            // Keep ongoing and upcoming events in range.
            if occ_end < now_naive || occ > window_end {
                continue;
            }
            let title = {
                let t = r.summary.trim();
                if t.is_empty() {
                    UNTITLED.to_string()
                } else {
                    t.to_string()
                }
            };
            let key = if r.uid.is_empty() { &title } else { &r.uid };
            let id = format!("{}#{}", key, occ.format("%Y%m%dT%H%M%S"));
            if !seen.insert(id.clone()) {
                continue; // Emit each ID once
            }
            out.push(CalendarEvent {
                id,
                title,
                start: occ.format(WALL_FMT).to_string(),
                // Return an end only when DTEND was present.
                end: end_local.map(|_| occ_end.format(WALL_FMT).to_string()),
                location: r.location.clone().filter(|s| !s.trim().is_empty()),
                kind,
                absent: signals.absent(),
                series: series.clone(),
                guests: guests.clone(),
            });
        }
    }

    out.sort_by(|a, b| a.start.cmp(&b.start));
    out.truncate(max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// Fix the clock in JST for reproducible tests.
    fn jst(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(9 * 3600)
            .unwrap()
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .unwrap()
    }

    fn wrap(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{body}\r\nEND:VCALENDAR\r\n")
    }

    #[test]
    fn unfold_joins_continuation_lines() {
        let lines = unfold_lines("SUMMARY:長い\r\n タイトル\r\nUID:x");
        assert_eq!(lines, vec!["SUMMARY:長いタイトル", "UID:x"]);
    }

    #[test]
    fn split_property_handles_params_and_quoted_colon() {
        let (n, p, v) = split_property("DTSTART;TZID=\"Asia/Tokyo\":20260115T150000").unwrap();
        assert_eq!(n, "DTSTART");
        assert_eq!(p, "TZID=\"Asia/Tokyo\"");
        assert_eq!(v, "20260115T150000");
    }

    #[test]
    fn unescape_text_handles_iana_escapes() {
        assert_eq!(unescape_text(r"A\, B\; C\nD\\E"), "A, B; C\nD\\E");
    }

    #[test]
    fn utc_time_converts_to_local() {
        // 06:00 UTC is 15:00 JST.
        let ics =
            wrap("BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:朝会\r\nDTSTART:20260115T060000Z\r\nEND:VEVENT");
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].title, "朝会");
        assert_eq!(ev[0].start, "2026-01-15T15:00:00");
    }

    #[test]
    fn all_day_event_is_excluded() {
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:休暇\r\nDTSTART;VALUE=DATE:20260116\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
        assert!(ev.is_empty());
    }

    #[test]
    fn floating_time_treated_as_local() {
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:面談\r\nDTSTART;TZID=Asia/Tokyo:20260116T110000\r\nDTEND;TZID=Asia/Tokyo:20260116T120000\r\nLOCATION:301 室\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].start, "2026-01-16T11:00:00");
        assert_eq!(ev[0].end.as_deref(), Some("2026-01-16T12:00:00"));
        assert_eq!(ev[0].location.as_deref(), Some("301 室"));
    }

    #[test]
    fn weekly_rrule_expands_next_occurrences() {
        // Past start with weekly meetings on Thursday at 15:00.
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:週次定例\r\nDTSTART;TZID=Asia/Tokyo:20250102T150000\r\nDTEND;TZID=Asia/Tokyo:20250102T160000\r\nRRULE:FREQ=WEEKLY;BYDAY=TH\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 8, 0), 14, 20);
        // Expect January 15 and 22, 2026.
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].start, "2026-01-15T15:00:00");
        assert_eq!(ev[1].start, "2026-01-22T15:00:00");
    }

    #[test]
    fn weekly_rrule_with_exdate_skips_instance() {
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:週次定例\r\nDTSTART;TZID=Asia/Tokyo:20250102T150000\r\nRRULE:FREQ=WEEKLY;BYDAY=TH\r\nEXDATE;TZID=Asia/Tokyo:20260115T150000\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 8, 0), 14, 20);
        // EXDATE removes January 15, leaving January 22.
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].start, "2026-01-22T15:00:00");
    }

    #[test]
    fn daily_rrule_with_until_limits_range() {
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:毎日\r\nDTSTART;TZID=Asia/Tokyo:20260115T090000\r\nRRULE:FREQ=DAILY;UNTIL=20260116T235900Z\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
        // UNTIL limits results to January 15 and 16.
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].start, "2026-01-15T09:00:00");
        assert_eq!(ev[1].start, "2026-01-16T09:00:00");
    }

    #[test]
    fn window_filters_past_and_far_future() {
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:p\r\nSUMMARY:過去\r\nDTSTART;TZID=Asia/Tokyo:20260101T100000\r\nDTEND;TZID=Asia/Tokyo:20260101T110000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:f\r\nSUMMARY:遠い未来\r\nDTSTART;TZID=Asia/Tokyo:20260301T100000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:n\r\nSUMMARY:窓内\r\nDTSTART;TZID=Asia/Tokyo:20260116T100000\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 12, 0), 14, 20);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].title, "窓内");
    }

    #[test]
    fn ongoing_event_is_included() {
        // At 10:30 include the ongoing 10:00–11:00 meeting.
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:o\r\nSUMMARY:進行中\r\nDTSTART;TZID=Asia/Tokyo:20260115T100000\r\nDTEND;TZID=Asia/Tokyo:20260115T110000\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 10, 30), 14, 20);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].title, "進行中");
    }

    #[test]
    fn recurrence_id_override_dedups_master() {
        // Override the January 15 occurrence of a weekly Thursday meeting.
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:週次定例\r\nDTSTART;TZID=Asia/Tokyo:20250102T150000\r\nRRULE:FREQ=WEEKLY;BYDAY=TH\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:w\r\nSUMMARY:週次定例(変更)\r\nRECURRENCE-ID;TZID=Asia/Tokyo:20260115T150000\r\nDTSTART;TZID=Asia/Tokyo:20260115T160000\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 8, 0), 8, 20);
        // Keep only the 16:00 replacement on January 15.
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].start, "2026-01-15T16:00:00");
        assert_eq!(ev[0].title, "週次定例(変更)");
        assert_eq!(ev[1].start, "2026-01-22T15:00:00");
    }

    #[test]
    fn max_events_truncates() {
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:毎日\r\nDTSTART;TZID=Asia/Tokyo:20260115T090000\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 30, 3);
        assert_eq!(ev.len(), 3); // Limit to three
    }

    #[test]
    fn valarm_does_not_clobber_event_title() {
        // A nested email alarm's summary must not replace the event title.
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:本物の会議\r\nLOCATION:本物の場所\r\nDTSTART;TZID=Asia/Tokyo:20260116T100000\r\nBEGIN:VALARM\r\nACTION:EMAIL\r\nSUMMARY:リマインダ件名\r\nLOCATION:アラーム場所\r\nDESCRIPTION:通知\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].title, "本物の会議");
        assert_eq!(ev[0].location.as_deref(), Some("本物の場所"));
    }

    #[test]
    fn non_ascii_lines_do_not_panic() {
        // A multibyte UID can straddle byte offsets used for BEGIN checks.
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:日本語の予定\r\nSUMMARY:定例\r\nDTSTART;TZID=Asia/Tokyo:20260116T100000\r\nEND:VEVENT",
        );
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].title, "定例");
        assert!(ev[0].id.starts_with("日本語の予定#"));
    }

    #[test]
    fn kind_and_series_from_feed() {
        use crate::calendar::EventKind;
        let me = "ATTENDEE;CN=me:mailto:me@x";
        let other = "ATTENDEE;CUTYPE=INDIVIDUAL:mailto:a@x";
        let room = "ATTENDEE;CUTYPE=ROOM;CN=\"3F\":mailto:room@x";
        let meet = "X-GOOGLE-CONFERENCE:https://meet.google.com/abc";
        let weekly = "RRULE:FREQ=WEEKLY";
        let org = "ORGANIZER;CN=o:mailto:";
        let no = "ATTENDEE;PARTSTAT=DECLINED;CN=me:mailto:Me@x";
        let other_no = "ATTENDEE;PARTSTAT=DECLINED:mailto:a@x";
        for (extra, want, series) in [
            (meet, EventKind::Online, None),
            ("DESCRIPTION:https://zoom.us/j/1", EventKind::Online, None),
            (&format!("{me}\r\n{other}"), EventKind::InPerson, None),
            (&format!("{me}\r\n{room}"), EventKind::None, None),
            (me, EventKind::None, None),
            (&format!("{me}\r\n{org}a@x"), EventKind::InPerson, None),
            (&format!("{me}\r\n{org}me@x"), EventKind::None, None),
            // Imported: an organizer and nobody else.
            (&format!("{org}a@x"), EventKind::None, None),
            (
                &format!("{me}\r\n{org}unknownorganizer@calendar.google.com"),
                EventKind::None,
                None,
            ),
            (&format!("{me}\r\n{org}"), EventKind::None, None),
            (&format!("{no}\r\n{other}\r\n{meet}"), EventKind::None, None),
            (&format!("{no}\r\n{org}me@x"), EventKind::None, None),
            (
                &format!("{me}\r\n{other_no}\r\n{meet}"),
                EventKind::Online,
                None,
            ),
            (weekly, EventKind::None, Some("u")),
        ] {
            let ics = wrap(&format!(
                "BEGIN:VEVENT\r\nUID:u@google.com\r\nSUMMARY:予定\r\nDTSTART;TZID=Asia/Tokyo:20260116T100000\r\n{extra}\r\nEND:VEVENT"
            ));
            let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
            assert_eq!(ev[0].kind, want, "{extra}");
            assert_eq!(ev[0].absent, extra.starts_with(no), "{extra}");
            assert_eq!(ev[0].series.as_deref(), series, "{extra}");
        }
    }

    #[test]
    fn guests_are_named_people_other_than_the_user() {
        let ics = wrap(concat!(
            "BEGIN:VEVENT\r\nUID:u\r\nSUMMARY:予定\r\nDTSTART;TZID=Asia/Tokyo:20260116T100000\r\n",
            "ATTENDEE;CN=Me;PARTSTAT=ACCEPTED:mailto:Me@x\r\n",
            "ATTENDEE;CUTYPE=INDIVIDUAL;CN=\"Sato, Taro: PM\";PARTSTAT=ACCEPTED:mailto:a@x\r\n",
            "ATTENDEE;CUTYPE=ROOM;CN=3F:mailto:room@x\r\n",
            "ATTENDEE;CUTYPE=GROUP;CN=Team:mailto:team@x\r\n",
            "ATTENDEE;PARTSTAT=DECLINED;CN=No:mailto:no@x\r\n",
            "ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:b@x\r\n",
            "ATTENDEE;CN=c@x:mailto:c@x\r\n",
            // A repeat once the escape is gone.
            "ATTENDEE;CN=\"sato\\, taro: pm\":mailto:d@x\r\n",
            "ATTENDEE;CN=\"O^'Neil\";CUTYPE=INDIVIDUAL:mailto:e@x\r\n",
            "ATTENDEE;CN=A^B ^^ X^Nguyen^:mailto:f@x\r\n",
            "END:VEVENT"
        ));
        let names = |owner: &str| {
            let ev = parse_and_expand(&ics, owner, jst(2026, 1, 15, 0, 0), 14, 20);
            ev[0].guests.clone()
        };
        let caret = "A^B ^ X^Nguyen^";
        assert_eq!(names("me@x"), ["Sato, Taro: PM", "O\"Neil", caret]);
        // A secondary calendar does not know the user.
        assert_eq!(names(""), ["Me", "Sato, Taro: PM", "O\"Neil", caret]);
    }

    #[test]
    fn guests_stop_at_30() {
        let attendees: String = (0..40)
            .map(|i| format!("ATTENDEE;CN=Guest {i}:mailto:g{i}@x\r\n"))
            .collect();
        let ics = wrap(&format!(
            "BEGIN:VEVENT\r\nUID:u\r\nDTSTART;TZID=Asia/Tokyo:20260116T100000\r\n{attendees}END:VEVENT"
        ));
        let ev = parse_and_expand(&ics, "me@x", jst(2026, 1, 15, 0, 0), 14, 20);
        assert_eq!(ev[0].guests.len(), 30);
        assert_eq!(ev[0].guests[29], "Guest 29");
    }

    #[test]
    fn guests_without_the_owners_address_need_two_people() {
        use crate::calendar::EventKind;
        for (extra, want) in [
            ("ORGANIZER:mailto:me@x", EventKind::None),
            (
                "ORGANIZER:mailto:me@x\r\nATTENDEE:mailto:a@x",
                EventKind::InPerson,
            ),
            // The calendar organizes it, and only the user is invited.
            (
                "ORGANIZER:mailto:c1@group.calendar.google.com\r\nATTENDEE:mailto:me@x",
                EventKind::None,
            ),
        ] {
            let ics = wrap(&format!(
                "BEGIN:VEVENT\r\nUID:u\r\nSUMMARY:予定\r\nDTSTART;TZID=Asia/Tokyo:20260116T100000\r\n{extra}\r\nEND:VEVENT"
            ));
            let ev = parse_and_expand(&ics, "", jst(2026, 1, 15, 0, 0), 14, 20);
            assert_eq!(ev[0].kind, want, "{extra}");
        }
    }
}
