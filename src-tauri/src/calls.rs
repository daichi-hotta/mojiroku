//! Asks whether to record a call that is not in the calendar (ADR-0081, Issue #3).
//!
//! macOS knows which apps have the microphone open. mojiroku reads that list and looks for Zoom and
//! Teams in it. It opens no microphone and hears nothing.

#[cfg(target_os = "macos")]
mod mic_users;
/// Not built for Windows yet: no app ever has the microphone, so mojiroku never asks.
#[cfg(not(target_os = "macos"))]
mod mic_users {
    pub(super) fn bundle_ids() -> Vec<String> {
        Vec::new()
    }
}

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::commands::resolve_app_data_dir;
use crate::mic::MicState;
use crate::scheduler::{SchedulerState, StartingMeeting};
use crate::settings;
use crate::system_audio::SystemAudioState;

/// A call has the microphone open at two looks in a row. Opening the audio settings of an app takes less.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// How long the microphone must be closed until the call is over. An app can let go of it for a moment.
const OVER_AFTER: TimeDelta = TimeDelta::seconds(30);
/// Looks that are this far apart had the Mac asleep between them. A call after waking is another one.
const ASLEEP_AFTER: TimeDelta = TimeDelta::seconds(60);
/// How long a question waits for the calendar after the start of mojiroku.
const WAIT_FOR_CALENDAR: TimeDelta = TimeDelta::seconds(60);

#[derive(Debug, Clone, Copy, PartialEq)]
enum CallApp {
    Zoom,
    Teams,
}

impl CallApp {
    /// The app of a process. Part of an app can have the microphone, as
    /// `com.microsoft.teams2.modulehost` does in a Teams call.
    fn of_bundle(id: &str) -> Option<Self> {
        let is = |app: &str| {
            id.strip_prefix(app)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        if is("us.zoom.xos") {
            Some(Self::Zoom)
        } else if is("com.microsoft.teams2") || is("com.microsoft.teams") {
            Some(Self::Teams)
        } else {
            None
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Zoom => "Zoom",
            Self::Teams => "Microsoft Teams",
        }
    }
}

/// One call, from the first look that saw it to the last.
struct Call {
    app: CallApp,
    since: DateTime<Utc>,
    seen: DateTime<Utc>,
    /// The first look that found the microphone closed.
    closed: Option<DateTime<Utc>>,
    looks: u32,
    /// The question was asked, or something else took care of the call.
    settled: bool,
    /// The question may still be open.
    asked: bool,
}

/// Whether a call needs a question.
#[derive(Clone, Copy, PartialEq)]
enum Cover {
    No,
    /// The calendar is not known yet.
    Unknown,
    /// mojiroku records already, or a meeting in the calendar runs.
    Yes,
}

#[derive(Debug, PartialEq)]
enum Step {
    Ask(CallApp),
    /// The call is over or something else takes care of it, so its question must go.
    Over(CallApp),
}

/// Turns the looks into one question for each call. The time is that of the clock on the wall, because
/// `Instant` stops while the Mac sleeps, and a call after waking is another one.
#[derive(Default)]
struct Watch(Vec<Call>);

impl Watch {
    fn look(&mut self, now: DateTime<Utc>, apps: &[CallApp], cover: Cover) -> Vec<Step> {
        let mut steps = Vec::new();
        self.0.retain_mut(|call| {
            let open = apps.contains(&call.app);
            if !open {
                call.closed.get_or_insert(now);
            }
            let over = call.closed.is_some_and(|at| now - at >= OVER_AFTER)
                || now - call.seen >= ASLEEP_AFTER;
            if over && call.asked {
                steps.push(Step::Over(call.app));
            }
            // An opening that ended before its question was no call.
            !over && (call.settled || open)
        });
        for &app in apps {
            let at = self.0.iter().position(|call| call.app == app);
            let at = at.unwrap_or_else(|| {
                self.0.push(Call {
                    app,
                    since: now,
                    seen: now,
                    closed: None,
                    looks: 0,
                    settled: false,
                    asked: false,
                });
                self.0.len() - 1
            });
            let call = &mut self.0[at];
            call.seen = now;
            call.closed = None;
            call.looks += 1;
            if cover == Cover::Yes {
                call.settled = true;
                if std::mem::take(&mut call.asked) {
                    steps.push(Step::Over(app));
                }
            }
            let wait = cover == Cover::Unknown && now - call.since < WAIT_FOR_CALENDAR;
            if !call.settled && call.looks >= 2 && !wait {
                (call.settled, call.asked) = (true, true);
                steps.push(Step::Ask(app));
            }
        }
        steps
    }
}

/// Start looking once from setup.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(run(app));
}

async fn run(app: AppHandle) {
    let Ok(data_dir) = resolve_app_data_dir(&app) else {
        return;
    };
    let mut watch = Watch::default();
    let mut timer = tokio::time::interval(LOOK_EVERY);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        timer.tick().await;
        // Read each time, so that the switch counts at once.
        let cfg = settings::load(&data_dir);
        if !cfg.call_record_prompt {
            if !watch.0.is_empty() {
                watch = Watch::default();
                take_back(&app, None);
            }
            continue;
        }
        let mut apps = Vec::new();
        for caller in mic_users::bundle_ids()
            .iter()
            .filter_map(|id| CallApp::of_bundle(id))
        {
            if !apps.contains(&caller) {
                apps.push(caller);
            }
        }
        for step in watch.look(Utc::now(), &apps, cover(&app, cfg.auto_record_prompt)) {
            match step {
                Step::Ask(caller) => ask(&app, cfg.effective_language(), caller),
                Step::Over(caller) => take_back(&app, Some(caller)),
            }
        }
    }
}

fn cover(app: &AppHandle, calendar_asks: bool) -> Cover {
    let calendar = app.state::<SchedulerState>();
    // Its events stay for a moment after the user turned the calendar prompt off.
    let in_calendar = calendar_asks && calendar.asks_about(chrono::Local::now().naive_local());
    if is_recording(app) || in_calendar {
        Cover::Yes
    } else if calendar_asks && !calendar.is_known() {
        Cover::Unknown
    } else {
        Cover::No
    }
}

pub(crate) fn is_recording(app: &AppHandle) -> bool {
    app.state::<MicState>().0.lock().unwrap().is_some()
        || app.state::<SystemAudioState>().0.lock().unwrap().is_some()
}

fn ask(app: &AppHandle, lang: &str, caller: CallApp) {
    let name = caller.name();
    let (title, body) = if lang == "en" {
        (
            format!("{name} is using the microphone"),
            "In a meeting? You can record it.",
        )
    } else {
        (
            format!("{name} がマイクを使っています"),
            "会議中なら、録音できます。",
        )
    };
    // Shown only with permission.
    let _ = app.notification().builder().title(title).body(body).show();

    let meeting = StartingMeeting::call(name, chrono::Local::now().naive_local());
    app.state::<SchedulerState>().offer(meeting.clone());
    let _ = app.emit("meeting://starting", meeting);
}

/// A question that nobody answered must not come up after the call. `None` is a call in any app.
fn take_back(app: &AppHandle, caller: Option<CallApp>) {
    let id = app
        .state::<SchedulerState>()
        .take_back_call(caller.map(CallApp::name));
    if let Some(id) = id {
        let _ = app.emit("meeting://call-over", id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_app_of_a_process() {
        use CallApp::*;
        for (id, app) in [
            ("us.zoom.xos", Some(Zoom)),
            ("com.microsoft.teams2", Some(Teams)),
            ("com.microsoft.teams2.modulehost", Some(Teams)),
            ("com.microsoft.teams", Some(Teams)),
            ("com.microsoft.teamsomething", None),
            ("us.zoom.xosmetics", None),
            ("com.google.Chrome.helper", None),
            ("", None),
        ] {
            assert_eq!(CallApp::of_bundle(id), app, "{id}");
        }
    }

    /// Looks at these seconds. The letters are the apps with the microphone, `z` and `t`. `!` is a call
    /// that something else covers, and `?` a calendar that is not known yet.
    fn looks(looks: &[(i64, &str)]) -> Vec<(i64, Step)> {
        let mut watch = Watch::default();
        let mut steps = Vec::new();
        for (second, look) in looks {
            let apps: Vec<CallApp> = look
                .chars()
                .filter_map(|c| match c {
                    'z' => Some(CallApp::Zoom),
                    't' => Some(CallApp::Teams),
                    _ => None,
                })
                .collect();
            let cover = match look.chars().last() {
                Some('!') => Cover::Yes,
                Some('?') => Cover::Unknown,
                _ => Cover::No,
            };
            let now = DateTime::UNIX_EPOCH + TimeDelta::seconds(*second);
            let found = watch.look(now, &apps, cover);
            steps.extend(found.into_iter().map(|step| (*second, step)));
        }
        steps
    }

    const ZOOM: Step = Step::Ask(CallApp::Zoom);
    const TEAMS: Step = Step::Ask(CallApp::Teams);
    const ZOOM_OVER: Step = Step::Over(CallApp::Zoom);

    #[test]
    fn asks_once_for_each_call() {
        assert_eq!(looks(&[(0, "z"), (10, "z"), (20, "z")]), [(10, ZOOM)]);
        // Letting go of the microphone for a moment is the same call.
        assert_eq!(
            looks(&[
                (0, "z"),
                (10, "z"),
                (20, ""),
                (30, ""),
                (40, "z"),
                (50, "z")
            ]),
            [(10, ZOOM)]
        );
        // Another call soon after the first, and one after the Mac slept.
        assert_eq!(
            looks(&[
                (0, "z"),
                (10, "z"),
                (20, ""),
                (50, ""),
                (60, "z"),
                (70, "z")
            ]),
            [(10, ZOOM), (50, ZOOM_OVER), (70, ZOOM)]
        );
        assert_eq!(
            looks(&[(0, "z"), (10, "z"), (3600, "z"), (3610, "z")]),
            [(10, ZOOM), (3600, ZOOM_OVER), (3610, ZOOM)]
        );
    }

    #[test]
    fn follows_two_apps_at_a_time() {
        assert_eq!(
            looks(&[(0, "z"), (10, "z"), (20, "tz"), (30, "tz"), (40, "z")]),
            [(10, ZOOM), (30, TEAMS)]
        );
    }

    #[test]
    fn does_not_ask_about_a_short_or_a_covered_call() {
        // The audio settings, twice.
        assert_eq!(looks(&[(0, "z"), (10, ""), (20, "z"), (30, "")]), []);
        // Recorded or in the calendar at any look, also when that ends before the call.
        assert_eq!(looks(&[(0, "z!"), (10, "z"), (20, "z")]), []);
        assert_eq!(looks(&[(0, "z"), (10, "z!"), (20, "z")]), []);
    }

    #[test]
    fn a_meeting_or_a_recording_takes_the_question_back() {
        assert_eq!(
            looks(&[(0, "z"), (10, "z"), (20, "z!"), (30, "z!"), (40, "z")]),
            [(10, ZOOM), (20, ZOOM_OVER)]
        );
    }

    #[test]
    fn waits_a_minute_for_the_calendar() {
        assert_eq!(looks(&[(0, "z?"), (10, "z?"), (20, "z!"), (30, "z")]), []);
        assert_eq!(looks(&[(0, "z?"), (10, "z?"), (20, "z")]), [(20, ZOOM)]);
        assert_eq!(
            looks(&[(0, "z?"), (20, "z?"), (40, "z?"), (60, "z?")]),
            [(60, ZOOM)]
        );
    }
}
