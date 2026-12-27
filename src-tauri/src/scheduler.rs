//! Meeting start scheduler (ADR-0026).
//!
//! A menu bar task polls calendar events with Tokio.
//!
//! macOS notifications bring the app forward. Confirm recording in the app using
//! SchedulerState::pending so the prompt works without a click callback.

use crate::commands::{core_err, export::fetch_calendar_events, resolve_app_data_dir};
use crate::settings;
use chrono::{Duration as ChronoDuration, Local, NaiveDateTime};
use mojiroku_core::calendar::{choices, CalendarEvent, EventKind, UNTITLED};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

/// Polling interval bounds the delay after an event starts.
const CHECK_INTERVAL: Duration = Duration::from_secs(30);
/// Refresh the calendar every few ticks. Check starts against cached events.
const FETCH_EVERY_TICKS: u64 = 6;
/// Allow recent starts within this grace period after restarts.
const START_GRACE_MIN: i64 = 5;
/// Assumed duration for events without end times.
const ASSUMED_MEETING_MIN: i64 = 60;
/// Local format for CalendarEvent start and end.
const WALL_FMT: &str = "%Y-%m-%dT%H:%M:%S";

/// Send newly started meetings to the frontend.
#[derive(Debug, Clone, Serialize)]
pub struct StartingMeeting {
    /// Unique occurrence ID from CalendarEvent.
    pub id: String,
    /// Use the event title for recording.
    pub title: String,
    /// Local start time.
    pub start: String,
    /// Local end time, absent without DTEND.
    pub end: Option<String>,
    /// Online or in person. Events of kind none never prompt.
    pub kind: EventKind,
    /// Recurring series ID, absent for an event that happens once.
    pub series: Option<String>,
    /// Names of the invited people, suggested as participants and saved only when chosen.
    pub guests: Vec<String>,
    /// The app of a call that is not in the calendar (ADR-0081). Its title is empty.
    pub app: Option<String>,
}

impl StartingMeeting {
    /// A call that is not in the calendar.
    pub(crate) fn call(app: &str, now: NaiveDateTime) -> Self {
        let start = now.format(WALL_FMT).to_string();
        Self {
            id: format!("call-{start}"),
            title: String::new(),
            start,
            end: None,
            kind: EventKind::Online,
            series: None,
            guests: Vec::new(),
            app: Some(app.to_string()),
        }
    }
}

pub struct SchedulerState {
    /// The latest triggered meeting, until the user answers the prompt.
    pending: Mutex<Option<StartingMeeting>>,
    /// The events of the last fetch, also those that never prompt.
    events: Mutex<Vec<CalendarEvent>>,
    /// Whether a fetch has told what is in the calendar.
    known: AtomicBool,
}

impl SchedulerState {
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(None),
            events: Mutex::new(Vec::new()),
            known: AtomicBool::new(false),
        }
    }

    /// Whether [`Self::asks_about`] knows the calendar. It does not right after the start of mojiroku.
    pub(crate) fn is_known(&self) -> bool {
        self.known.load(Ordering::Relaxed)
    }

    /// Whether the calendar takes care of this time, so that a call then needs no question of its own:
    /// a meeting runs or is about to start. That the user is not asked about it was their choice.
    pub(crate) fn asks_about(&self, now: NaiveDateTime) -> bool {
        has_meeting(&self.events.lock().unwrap(), now)
    }

    /// Keep a prompt until the user answers it.
    pub(crate) fn offer(&self, meeting: StartingMeeting) {
        *self.pending.lock().unwrap() = Some(meeting);
    }

    /// Remove the prompt of a call that is over. Returns its ID if nobody answered it. `None` is a call
    /// in any app.
    pub(crate) fn take_back_call(&self, app: Option<&str>) -> Option<String> {
        let mut pending = self.pending.lock().unwrap();
        pending
            .take_if(|meeting| {
                meeting.app.is_some() && (app.is_none() || meeting.app.as_deref() == app)
            })
            .map(|meeting| meeting.id)
    }
}

/// People join a few minutes early, and the calendar asks at the start.
const JOIN_EARLY_MIN: i64 = 10;

fn has_meeting(events: &[CalendarEvent], now: NaiveDateTime) -> bool {
    let wall = |s: &str| NaiveDateTime::parse_from_str(s, WALL_FMT).ok();
    let assumed = ChronoDuration::minutes(ASSUMED_MEETING_MIN);
    events
        .iter()
        .filter(|event| event.kind != EventKind::None && !event.absent)
        .filter_map(|event| Some((wall(&event.start)?, event.end.as_deref().and_then(wall))))
        .any(|(start, end)| {
            let soon = now < start && start - now <= ChronoDuration::minutes(JOIN_EARLY_MIN);
            soon || still_running(now, start, end, assumed)
        })
}

/// Read the latest recording prompt without consuming it.
#[tauri::command]
pub(crate) fn get_pending_meeting(
    state: tauri::State<'_, SchedulerState>,
) -> Option<StartingMeeting> {
    state.pending.lock().unwrap().clone()
}

/// Clear the prompt after recording starts or the user dismisses it. Another event that started
/// meanwhile keeps its prompt.
#[tauri::command]
pub(crate) fn clear_pending_meeting(state: tauri::State<'_, SchedulerState>, id: String) {
    let mut pending = state.pending.lock().unwrap();
    if pending.as_ref().is_some_and(|m| m.id == id) {
        *pending = None;
    }
}

/// What a recording takes from the calendar event in progress.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct EventNow {
    title: String,
    /// Suggestions for the participants. The recording saves only those the user selects.
    guests: Vec<String>,
}

/// The calendar event in progress, for a recording that starts now.
///
/// Keep time checks here to avoid duplicating them in the frontend.
#[tauri::command]
pub(crate) fn resolve_current_event(state: tauri::State<'_, SchedulerState>) -> Option<EventNow> {
    event_now(&state.events.lock().unwrap(), Local::now().naive_local())
}

/// An event the user is not asked about, or whose prompt was closed, still names the recording.
/// One the user declined does not. A meeting wins over another event, then the one that began last.
fn event_now(events: &[CalendarEvent], now: NaiveDateTime) -> Option<EventNow> {
    let wall = |s: &str| NaiveDateTime::parse_from_str(s, WALL_FMT).ok();
    let assumed = ChronoDuration::minutes(ASSUMED_MEETING_MIN);
    events
        .iter()
        .filter(|ev| !ev.absent && ev.title != UNTITLED)
        .filter_map(|ev| Some((wall(&ev.start)?, ev)))
        .filter(|(start, ev)| {
            let end = ev.end.as_deref().and_then(wall);
            still_running(now, *start, end, assumed)
        })
        .max_by_key(|(start, ev)| (ev.kind != EventKind::None, *start))
        .map(|(_, ev)| EventNow {
            title: ev.title.clone(),
            guests: ev.guests.clone(),
        })
}

/// Save or replace the prompt choice for a recurring event (#500).
#[tauri::command]
pub(crate) fn remember_event_choice(
    app: AppHandle,
    series: String,
    title: String,
    choice: String,
) -> Result<(), String> {
    choices::remember(&resolve_app_data_dir(&app)?, &series, &title, &choice).map_err(core_err)
}

/// Recurring events the user chose not to be asked about, newest first.
#[tauri::command]
pub(crate) fn list_silent_events(app: AppHandle) -> Result<Vec<choices::SilentEvent>, String> {
    choices::list_silent(&resolve_app_data_dir(&app)?).map_err(core_err)
}

/// Forget the choice so the rules decide again.
#[tauri::command]
pub(crate) fn ask_about_event(app: AppHandle, series: String) -> Result<(), String> {
    choices::forget(&resolve_app_data_dir(&app)?, &series).map_err(core_err)
}

/// Start the scheduler once from setup.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        run(app).await;
    });
}

async fn run(app: AppHandle) {
    // Resolve the fixed settings path at startup.
    let data_dir = match resolve_app_data_dir(&app) {
        Ok(d) => d,
        Err(_) => return,
    };
    // Deduplicate notified event IDs within this process.
    let mut notified: HashSet<String> = HashSet::new();
    // Check cached events every tick.
    let mut cached: Vec<CalendarEvent> = Vec::new();
    let publish = |events: &[CalendarEvent], known: bool| {
        if let Some(state) = app.try_state::<SchedulerState>() {
            *state.events.lock().unwrap() = events.to_vec();
            state.known.store(known, Ordering::Relaxed);
        }
    };
    let mut ticks: u64 = 0;
    // Whether the state of the calendar is known since the start.
    let mut fetched = false;
    // The first tick comes at once: the user may have just restarted the app to give a permission,
    // and the event in progress must name the recording.
    let mut timer = tokio::time::interval(CHECK_INTERVAL);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        timer.tick().await;

        // Read settings each tick to react promptly to toggles.
        let cfg = settings::load(&data_dir);
        if !cfg.auto_record_prompt {
            // Clear cached events while disabled and refresh immediately on reactivation.
            ticks = 0;
            cached.clear();
            publish(&cached, false);
            continue;
        }
        let lang = cfg.effective_language().to_string();

        // Fetch calendars every few minutes. Keep blocking calls off the async thread.
        if ticks.is_multiple_of(FETCH_EVERY_TICKS) {
            let now_fixed = Local::now().fixed_offset();
            match tauri::async_runtime::spawn_blocking(move || fetch_calendar_events(now_fixed))
                .await
            {
                Ok(Ok(ev)) => {
                    fetched = true;
                    cached = ev;
                    publish(&cached, true);
                }
                // Disconnected: its events must neither prompt nor name a recording.
                Ok(Err(e)) if e == "error.calendar.not_connected" => {
                    fetched = true;
                    cached.clear();
                    publish(&cached, true);
                }
                // A network error passes. Keep the last events until then.
                _ => {}
            }
        }
        // Without a network yet, as right after a login, try again on the next tick.
        if fetched {
            ticks = ticks.wrapping_add(1);
        }

        let now = Local::now().naive_local();
        let grace = ChronoDuration::minutes(START_GRACE_MIN);
        // Read the choices each tick so a change counts without a restart (#500).
        // An unreadable file must not silence the prompts.
        let saved = choices::load(&data_dir).unwrap_or_default();
        for ev in &cached {
            let kind = choices::prompt_kind(ev.kind, ev.series.as_deref(), &saved);
            let Some(kind) = kind.filter(|_| !notified.contains(&ev.id)) else {
                continue;
            };
            let start = match NaiveDateTime::parse_from_str(&ev.start, WALL_FMT) {
                Ok(s) => s,
                Err(_) => continue,
            };
            if started_within(now, start, grace) {
                notified.insert(ev.id.clone());
                fire(&app, &lang, ev, kind);
            }
        }
    }
}

/// Has the event started within the grace period?
fn started_within(now: NaiveDateTime, start: NaiveDateTime, grace: ChronoDuration) -> bool {
    start <= now && now < start + grace
}

/// Has the event started without ending yet?
///
/// The five-minute window controls notifications. Titles remain valid throughout the meeting. Keep
/// both policies together with separate constants.
fn still_running(
    now: NaiveDateTime,
    start: NaiveDateTime,
    end: Option<NaiveDateTime>,
    assumed: ChronoDuration,
) -> bool {
    if now < start {
        return false;
    }
    // Treat an end before the start as an unknown duration.
    match end.filter(|e| *e > start) {
        Some(e) => now < e,
        None => now < start + assumed,
    }
}

/// Notify the user, update pending state and emit the frontend event.
fn fire(app: &AppHandle, lang: &str, ev: &CalendarEvent, kind: EventKind) {
    let meeting = StartingMeeting {
        id: ev.id.clone(),
        title: ev.title.clone(),
        start: ev.start.clone(),
        end: ev.end.clone(),
        kind,
        series: ev.series.clone(),
        guests: ev.guests.clone(),
        app: None,
    };

    let (title, body) = if lang == "en" {
        (
            "Meeting started".to_string(),
            format!("\"{}\" — start recording?", ev.title),
        )
    } else {
        (
            "会議が始まりました".to_string(),
            format!("「{}」— 録音しますか？", ev.title),
        )
    };
    // Show notifications only with permission.
    let _ = app.notification().builder().title(title).body(body).show();

    if let Some(state) = app.try_state::<SchedulerState>() {
        state.offer(meeting.clone());
    }
    // Prompt immediately if the window is open.
    let _ = app.emit("meeting://starting", meeting);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, WALL_FMT).unwrap()
    }

    #[test]
    fn fires_only_when_started_and_within_grace() {
        let now = dt("2026-07-18T10:03:00");
        let grace = ChronoDuration::minutes(START_GRACE_MIN); // Five minutes

        // Trigger at the start or three minutes later.
        assert!(started_within(now, dt("2026-07-18T10:03:00"), grace));
        assert!(started_within(now, dt("2026-07-18T10:00:00"), grace));
        // Skip an event starting in two minutes.
        assert!(!started_within(now, dt("2026-07-18T10:05:00"), grace));
        // Skip events that started six minutes ago.
        assert!(!started_within(now, dt("2026-07-18T09:57:00"), grace));
        // Exclude exactly five minutes ago.
        assert!(!started_within(now, dt("2026-07-18T09:58:00"), grace));
    }

    #[test]
    fn a_meeting_in_the_calendar_covers_a_call() {
        let event = |kind, absent| CalendarEvent {
            id: "e".into(),
            title: "Sync".into(),
            start: "2026-07-18T10:00:00".into(),
            end: Some("2026-07-18T10:30:00".into()),
            location: None,
            kind,
            absent,
            series: None,
            guests: Vec::new(),
        };
        let covers =
            |event: CalendarEvent, at: &str| has_meeting(&[event], dt(&format!("2026-07-18T{at}")));
        // Ten minutes before the start until the end.
        assert!(!covers(event(EventKind::Online, false), "09:49:59"));
        assert!(covers(event(EventKind::Online, false), "09:50:00"));
        assert!(covers(event(EventKind::InPerson, false), "10:29:59"));
        assert!(!covers(event(EventKind::Online, false), "10:30:00"));
        // The calendar does not ask about these.
        assert!(!covers(event(EventKind::None, false), "10:10:00"));
        assert!(!covers(event(EventKind::Online, true), "10:10:00"));
    }

    #[test]
    fn only_the_prompt_of_a_call_is_taken_back() {
        let state = SchedulerState::new();
        state.offer(StartingMeeting::call("Zoom", dt("2026-07-18T10:00:00")));
        assert_eq!(state.take_back_call(Some("Microsoft Teams")), None);
        assert_eq!(
            state.take_back_call(Some("Zoom")).as_deref(),
            Some("call-2026-07-18T10:00:00")
        );
        let of_calendar = StartingMeeting {
            app: None,
            ..StartingMeeting::call("Zoom", dt("2026-07-18T10:00:00"))
        };
        state.offer(of_calendar);
        assert_eq!(state.take_back_call(None), None);
        assert!(state.pending.lock().unwrap().is_some());
    }

    #[test]
    fn title_and_guests_come_from_the_event_in_progress() {
        let event = |title: &str, start: &str, end: &str, kind| CalendarEvent {
            id: title.into(),
            title: title.into(),
            start: format!("2026-07-18T{start}:00"),
            end: Some(format!("2026-07-18T{end}:00")),
            location: None,
            kind,
            absent: false,
            series: None,
            guests: vec![format!("Guest of {title}")],
        };
        let declined = CalendarEvent {
            absent: true,
            ..event("Declined", "08:00", "14:00", EventKind::None)
        };
        let events = [
            declined,
            event(UNTITLED, "08:30", "14:00", EventKind::Online),
            event("Lecture", "09:00", "12:00", EventKind::None),
            event("Weekly", "10:00", "11:00", EventKind::Online),
            event("1on1", "10:30", "11:00", EventKind::InPerson),
            event("Lunch", "10:45", "13:00", EventKind::None),
        ];
        let now = |time: &str| event_now(&events, dt(&format!("2026-07-18T{time}:00")));
        let at = |time: &str| now(time).map(|ev| ev.title);
        assert_eq!(at("08:59"), None);
        assert_eq!(at("09:30").as_deref(), Some("Lecture"));
        // Six minutes late, after the prompt is gone.
        assert_eq!(at("10:06").as_deref(), Some("Weekly"));
        assert_eq!(at("10:50").as_deref(), Some("1on1"));
        assert_eq!(now("10:50").unwrap().guests, ["Guest of 1on1"]);
        assert_eq!(at("11:00").as_deref(), Some("Lunch"));
        assert_eq!(at("13:00"), None);
    }

    #[test]
    fn still_running_uses_end_when_present() {
        let assumed = ChronoDuration::minutes(ASSUMED_MEETING_MIN);
        let start = dt("2026-07-18T10:00:00");
        let end = Some(dt("2026-07-18T10:30:00"));

        // Active just after the start and just before the end.
        assert!(still_running(
            dt("2026-07-18T10:00:00"),
            start,
            end,
            assumed
        ));
        assert!(still_running(
            dt("2026-07-18T10:29:59"),
            start,
            end,
            assumed
        ));
        // Do not reuse titles at or after the end.
        assert!(!still_running(
            dt("2026-07-18T10:30:00"),
            start,
            end,
            assumed
        ));
        assert!(!still_running(
            dt("2026-07-18T11:00:00"),
            start,
            end,
            assumed
        ));
        // Inactive before the start.
        assert!(!still_running(
            dt("2026-07-18T09:59:59"),
            start,
            end,
            assumed
        ));
    }

    #[test]
    fn still_running_falls_back_to_assumed_length_without_end() {
        let assumed = ChronoDuration::minutes(ASSUMED_MEETING_MIN); // 60 minutes
        let start = dt("2026-07-18T10:00:00");

        // Assume one hour without an end time.
        assert!(still_running(
            dt("2026-07-18T10:59:59"),
            start,
            None,
            assumed
        ));
        assert!(!still_running(
            dt("2026-07-18T11:00:00"),
            start,
            None,
            assumed
        ));

        // Keep titles available beyond the five-minute notification window.
        assert!(still_running(
            dt("2026-07-18T10:06:00"),
            start,
            None,
            assumed
        ));
        assert!(!started_within(
            dt("2026-07-18T10:06:00"),
            start,
            ChronoDuration::minutes(START_GRACE_MIN)
        ));
    }

    #[test]
    fn still_running_treats_broken_end_as_unknown_length() {
        let assumed = ChronoDuration::minutes(ASSUMED_MEETING_MIN);
        let start = dt("2026-07-18T10:00:00");
        // An invalid end before the start falls back to the assumed duration.
        let broken = Some(dt("2026-07-18T09:00:00"));

        assert!(still_running(
            dt("2026-07-18T10:30:00"),
            start,
            broken,
            assumed
        ));
        assert!(!still_running(
            dt("2026-07-18T11:30:00"),
            start,
            broken,
            assumed
        ));
    }
}
