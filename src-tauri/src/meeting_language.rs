//! The transcription language of the running meeting and where it changes (Issue #365,
//! ADR-0061). `start_meeting_recording` begins the list with the language it gives the live
//! captions, the live worker reads the last entry before every window, and Stop turns the
//! moments into milliseconds for `recordings.language_switches`.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mojiroku_core::LanguageSwitch;

/// Going back to the previous language within this time undoes the last switch.
const UNDO_WINDOW: Duration = Duration::from_secs(5);

/// The switches of the running meeting; `None` when no meeting runs.
pub type MeetingLanguageHandle = Arc<Mutex<Option<Vec<(Instant, String)>>>>;

/// managed state, shared with the live worker through `MeetingLanguageHandle`.
#[derive(Default)]
pub struct MeetingLanguageState(pub MeetingLanguageHandle);

fn lock(handle: &MeetingLanguageHandle) -> MutexGuard<'_, Option<Vec<(Instant, String)>>> {
    handle
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Start the list of a new meeting with its first language.
pub fn begin(state: &MeetingLanguageState, language: &str) {
    *lock(&state.0) = Some(vec![(Instant::now(), language.to_owned())]);
}

/// End the meeting's list and return it (empty when none ran).
pub fn take(state: &MeetingLanguageState) -> Vec<(Instant, String)> {
    lock(&state.0).take().unwrap_or_default()
}

/// The language of the running meeting from now on.
pub fn current(handle: &MeetingLanguageHandle) -> Option<String> {
    lock(handle)
        .as_ref()
        .and_then(|list| list.last())
        .map(|(_, language)| language.clone())
}

/// Switch the running meeting to `language` (`ja` or `en`) from now on.
pub fn set(state: &MeetingLanguageState, language: &str) -> Result<(), String> {
    if language != "ja" && language != "en" {
        return Err(format!("unsupported transcription language: {language}"));
    }
    match lock(&state.0).as_mut() {
        Some(list) => {
            push_switch(list, Instant::now(), language);
            Ok(())
        }
        None => Err("error.meeting.not_running".into()),
    }
}

/// The language already chosen adds nothing; going back to the previous one within
/// `UNDO_WINDOW` of the last switch removes that switch, so both presses leave no trace.
fn push_switch(list: &mut Vec<(Instant, String)>, at: Instant, language: &str) {
    let n = list.len();
    if list.last().is_some_and(|(_, last)| last == language) {
        return;
    }
    if n >= 2
        && list[n - 2].1 == language
        && at.saturating_duration_since(list[n - 1].0) < UNDO_WINDOW
    {
        list.pop();
        return;
    }
    list.push((at, language.to_owned()));
}

/// The switches as milliseconds from `origin`, the first sample of the track the offline
/// transcription times by. The first entry is at 0, a switch before `origin` counts as 0,
/// and of several switches at the same millisecond only the last is kept. Empty when the whole
/// meeting is in the language it began with. One entry is left when the user switched before the
/// first sample, and it is saved like any switch, because Settings can say another language.
pub fn to_millis(list: &[(Instant, String)], origin: Option<Instant>) -> Vec<LanguageSwitch> {
    let mut out: Vec<LanguageSwitch> = Vec::new();
    for (index, (at, language)) in list.iter().enumerate() {
        let at_ms = match origin {
            Some(origin) if index > 0 => at.saturating_duration_since(origin).as_millis() as u64,
            _ => 0,
        };
        if out.last().is_some_and(|s| s.at_ms == at_ms) {
            out.pop();
        }
        if out.last().is_none_or(|s| s.language != *language) {
            out.push(LanguageSwitch {
                at_ms,
                language: language.clone(),
            });
        }
    }
    match (out.as_slice(), list.first()) {
        ([only], Some((_, first))) if only.language == *first => Vec::new(),
        _ => out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn languages(list: &[(Instant, String)]) -> Vec<&str> {
        list.iter().map(|(_, l)| l.as_str()).collect()
    }

    #[test]
    fn same_language_adds_nothing_and_a_quick_return_leaves_no_trace() {
        let t0 = Instant::now();
        let mut list = vec![(t0, "ja".to_owned())];
        push_switch(&mut list, t0 + Duration::from_secs(1), "ja");
        assert_eq!(languages(&list), ["ja"]);
        push_switch(&mut list, t0 + Duration::from_secs(10), "en");
        push_switch(&mut list, t0 + Duration::from_secs(12), "ja");
        assert_eq!(languages(&list), ["ja"], "a wrong press is undone");
        push_switch(&mut list, t0 + Duration::from_secs(20), "en");
        push_switch(&mut list, t0 + Duration::from_secs(26), "ja");
        assert_eq!(
            languages(&list),
            ["ja", "en", "ja"],
            "after 5 s it is a switch"
        );
        // Each press looks at the list as it is then.
        push_switch(&mut list, t0 + Duration::from_secs(27), "en");
        assert_eq!(languages(&list), ["ja", "en"]);
    }

    #[test]
    fn moments_become_milliseconds_from_the_first_sample() {
        let t0 = Instant::now();
        let origin = t0 + Duration::from_millis(300);
        let at = |ms| t0 + Duration::from_millis(ms);
        let list = vec![
            (t0, "ja".to_owned()),
            // Before the first sample: counts as 0 and replaces the start language.
            (at(100), "en".to_owned()),
            (at(10_300), "ja".to_owned()),
            // Two switches at the same millisecond: the last one wins.
            (at(20_300), "en".to_owned()),
            (at(20_300), "ja".to_owned()),
            (at(30_300), "en".to_owned()),
        ];
        let ms: Vec<_> = to_millis(&list, Some(origin))
            .into_iter()
            .map(|s| (s.at_ms, s.language))
            .collect();
        assert_eq!(
            ms,
            [
                (0, "en".into()),
                (10_000, "ja".into()),
                (30_000, "en".into())
            ]
        );
        assert!(to_millis(&list[..1], Some(origin)).is_empty(), "no switch");
        let early = to_millis(&list[..2], Some(origin));
        assert_eq!(early.len(), 1, "a switch before the first sample is kept");
        assert_eq!((early[0].at_ms, early[0].language.as_str()), (0, "en"));
        assert_eq!(to_millis(&list, None).len(), 1, "no audio: one language");
    }

    #[test]
    fn set_needs_a_meeting_and_a_supported_language() {
        let state = MeetingLanguageState::default();
        assert_eq!(set(&state, "en"), Err("error.meeting.not_running".into()));
        begin(&state, "ja");
        let err = set(&state, "fr").unwrap_err();
        assert!(!err.starts_with("error."));
        assert_eq!(current(&state.0).as_deref(), Some("ja"));
        assert_eq!(take(&state).len(), 1);
        assert_eq!(current(&state.0), None);
    }
}
