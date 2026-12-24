//! Meeting start scheduler (ADR-0026).
//!
//! A menu bar task polls calendar events with Tokio.
//!
//! macOS notifications bring the app forward. Confirm recording in the app using
//! SchedulerState::pending so the prompt works without a click callback.

use crate::commands::{core_err, export::fetch_calendar_events, resolve_app_data_dir};
use crate::settings;
use chrono::{Duration as ChronoDuration, Local, NaiveDateTime};
use mojiroku_core::calendar::{choices, EventKind};
use serde::Serialize;
use std::collections::HashSet;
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
}

/// Keep the latest triggered meeting for notification handling.
pub struct SchedulerState {
    pending: Mutex<Option<StartingMeeting>>,
}

impl SchedulerState {
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(None),
        }
    }
}

/// Read the latest recording prompt without consuming it.
#[tauri::command]
pub(crate) fn get_pending_meeting(
    state: tauri::State<'_, SchedulerState>,
) -> Option<StartingMeeting> {
    state.pending.lock().unwrap().clone()
}

/// Clear the prompt after recording starts or the user dismisses it.
#[tauri::command]
pub(crate) fn clear_pending_meeting(state: tauri::State<'_, SchedulerState>) {
    *state.pending.lock().unwrap() = None;
}

/// Use the event title only while the meeting is in progress.
///
/// Keep time checks here to avoid duplicating them in the frontend.
///
/// Prompts can outlive meetings until the user responds.
#[tauri::command]
pub(crate) fn resolve_meeting_title(state: tauri::State<'_, SchedulerState>) -> Option<String> {
    let pending = state.pending.lock().unwrap().clone()?;
    let start = NaiveDateTime::parse_from_str(&pending.start, WALL_FMT).ok()?;
    let end = pending
        .end
        .as_deref()
        .and_then(|e| NaiveDateTime::parse_from_str(e, WALL_FMT).ok());
    let now = Local::now().naive_local();
    still_running(
        now,
        start,
        end,
        ChronoDuration::minutes(ASSUMED_MEETING_MIN),
    )
    .then_some(pending.title)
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
    Ok(choices::list_silent(&resolve_app_data_dir(&app)?))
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
    let data_dir = match app.path().app_data_dir() {
        Ok(d) => d,
        Err(_) => return,
    };
    // Deduplicate notified event IDs within this process.
    let mut notified: HashSet<String> = HashSet::new();
    // Check cached events every tick.
    let mut cached: Vec<mojiroku_core::calendar::CalendarEvent> = Vec::new();
    let mut ticks: u64 = 0;

    loop {
        tokio::time::sleep(CHECK_INTERVAL).await;

        // Read settings each tick to react promptly to toggles.
        let cfg = settings::load(&data_dir);
        if !cfg.auto_record_prompt {
            // Clear cached events while disabled and refresh immediately on reactivation.
            ticks = 0;
            cached.clear();
            continue;
        }
        let lang = cfg.effective_language().to_string();

        // Fetch calendars every few minutes. Keep blocking calls off the async thread.
        if ticks.is_multiple_of(FETCH_EVERY_TICKS) {
            let now_fixed = Local::now().fixed_offset();
            if let Ok(Ok(ev)) =
                tauri::async_runtime::spawn_blocking(move || fetch_calendar_events(now_fixed)).await
            {
                cached = ev;
            }
        }
        ticks = ticks.wrapping_add(1);

        let now = Local::now().naive_local();
        let grace = ChronoDuration::minutes(START_GRACE_MIN);
        // Read the choices each tick so a change counts without a restart (#500).
        let saved = choices::load(&data_dir);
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
fn fire(app: &AppHandle, lang: &str, ev: &mojiroku_core::calendar::CalendarEvent, kind: EventKind) {
    let meeting = StartingMeeting {
        id: ev.id.clone(),
        title: ev.title.clone(),
        start: ev.start.clone(),
        // Use this event to resolve the meeting title.
        end: ev.end.clone(),
        kind,
        series: ev.series.clone(),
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
        *state.pending.lock().unwrap() = Some(meeting.clone());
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
