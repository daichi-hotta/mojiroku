//! Remember the calendar prompt choice for a recurring event (#500).
//!
//! Stored in app_data_dir/calendar-choices.json beside settings.json, outside Settings: an open
//! Settings screen writes its whole struct back and would undo a newer choice.

use super::EventKind;
use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const FILE: &str = "calendar-choices.json";
/// Keep at most this many series. The oldest choice goes first.
pub const MAX_CHOICES: usize = 200;

/// What the user chose for a series on the calendar prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Online,
    InPerson,
    Silent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub title: String,
    pub choice: Choice,
    /// Increases with each save, so the largest is the newest.
    pub order: u64,
}

/// Series ID to its saved choice.
pub type Choices = BTreeMap<String, Entry>;

/// A silent series for the frontend.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SilentEvent {
    pub series: String,
    pub title: String,
}

/// A missing or broken file means no choices.
pub fn load(data_dir: &Path) -> Choices {
    std::fs::read(data_dir.join(FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Write a new file and rename it over the old one.
fn save(data_dir: &Path, choices: &Choices) -> Result<()> {
    let io = |e: std::io::Error| CoreError::Io(e.to_string());
    let path = data_dir.join(FILE);
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_vec_pretty(choices).map_err(|e| CoreError::Io(e.to_string()))?;
    std::fs::create_dir_all(data_dir).map_err(io)?;
    std::fs::write(&tmp, &json).map_err(io)?;
    std::fs::rename(&tmp, &path).map_err(io)
}

fn check_series(series: &str) -> Result<&str> {
    match series.trim() {
        "" => Err(CoreError::Calendar("error.calendar.empty_series".into())),
        s => Ok(s),
    }
}

/// Save or replace the choice for a series.
pub fn remember(data_dir: &Path, series: &str, title: &str, choice: &str) -> Result<()> {
    let series = check_series(series)?;
    let choice: Choice = serde_json::from_value(choice.into())
        .map_err(|_| CoreError::Calendar("error.calendar.unknown_choice".into()))?;
    let mut choices = load(data_dir);
    let order = choices.values().map(|e| e.order + 1).max().unwrap_or(0);
    choices.insert(
        series.into(),
        Entry {
            title: title.into(),
            choice,
            order,
        },
    );
    while choices.len() > MAX_CHOICES {
        let oldest = choices.iter().min_by_key(|(_, e)| e.order);
        let oldest = oldest.map(|(s, _)| s.clone()).unwrap_or_default();
        choices.remove(&oldest);
    }
    save(data_dir, &choices)
}

/// Remove the choice so the rules decide again.
pub fn forget(data_dir: &Path, series: &str) -> Result<()> {
    let mut choices = load(data_dir);
    match choices.remove(check_series(series)?) {
        Some(_) => save(data_dir, &choices),
        None => Ok(()),
    }
}

/// Silent series, newest first.
pub fn list_silent(data_dir: &Path) -> Vec<SilentEvent> {
    let mut silent: Vec<_> = load(data_dir)
        .into_iter()
        .filter(|(_, e)| e.choice == Choice::Silent)
        .collect();
    silent.sort_by_key(|(_, e)| std::cmp::Reverse(e.order));
    let event = |(series, e): (String, Entry)| SilentEvent {
        series,
        title: e.title,
    };
    silent.into_iter().map(event).collect()
}

/// The kind to prompt with, or None for no notification and no prompt. Only meetings prompt
/// (#486): the rules calling an event none (declined this week, say) win over a saved choice.
pub fn prompt_kind(kind: EventKind, series: Option<&str>, choices: &Choices) -> Option<EventKind> {
    match series.and_then(|s| choices.get(s)).map(|e| e.choice) {
        _ if kind == EventKind::None => None,
        Some(Choice::Silent) => None,
        Some(Choice::Online) => Some(EventKind::Online),
        Some(Choice::InPerson) => Some(EventKind::InPerson),
        None => Some(kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("mojiroku-choices-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn missing_or_broken_file_means_no_choices() {
        let d = dir("broken");
        assert!(load(&d).is_empty());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(FILE), b"{not json").unwrap();
        assert!(load(&d).is_empty());
        remember(&d, "s1", "Weekly", "silent").unwrap();
        assert_eq!(load(&d).len(), 1);
    }

    #[test]
    fn remember_replaces_and_forget_removes() {
        let d = dir("replace");
        remember(&d, "s1", "Weekly", "silent").unwrap();
        remember(&d, "s2", "1on1", "silent").unwrap();
        remember(&d, "s3", "Standup", "online").unwrap();
        let titles: Vec<_> = list_silent(&d).into_iter().map(|e| e.title).collect();
        assert_eq!(titles, ["1on1", "Weekly"]);
        remember(&d, "s1", "Weekly sync", "in_person").unwrap();
        assert_eq!(load(&d)["s1"].choice, Choice::InPerson);
        forget(&d, "s2").unwrap();
        assert!(list_silent(&d).is_empty());
        assert!(!d.join("calendar-choices.json.tmp").exists());
    }

    #[test]
    fn rejects_unknown_choice_and_empty_series() {
        let d = dir("reject");
        for (series, choice) in [
            ("s1", "never"),
            ("s1", "Silent"),
            ("", "silent"),
            (" ", "online"),
        ] {
            assert!(
                remember(&d, series, "t", choice).is_err(),
                "{series:?} {choice}"
            );
        }
        assert!(forget(&d, "").is_err() && load(&d).is_empty());
    }

    #[test]
    fn keeps_at_most_200_and_drops_the_oldest() {
        let d = dir("limit");
        for i in 0..=MAX_CHOICES {
            remember(&d, &format!("s{i}"), "t", "silent").unwrap();
        }
        let choices = load(&d);
        assert_eq!(choices.len(), MAX_CHOICES);
        assert!(!choices.contains_key("s0") && choices.contains_key("s1"));
    }

    #[test]
    fn prompt_kind_follows_the_saved_choice() {
        let d = dir("kind");
        remember(&d, "quiet", "t", "silent").unwrap();
        remember(&d, "call", "t", "online").unwrap();
        remember(&d, "room", "t", "in_person").unwrap();
        let (choices, online, in_person) = (load(&d), EventKind::Online, EventKind::InPerson);
        let k = |kind, series| prompt_kind(kind, series, &choices);
        assert_eq!(k(online, Some("quiet")), None);
        assert_eq!(k(in_person, Some("call")), Some(online));
        assert_eq!(k(online, Some("room")), Some(in_person));
        // Declined this week: the rules say none, so no prompt despite the choice. No choice or a
        // one-off event keeps the rules' kind.
        assert_eq!(k(EventKind::None, Some("call")), None);
        assert_eq!(k(online, Some("other")), Some(online));
        assert_eq!(k(in_person, None), Some(in_person));
    }
}
