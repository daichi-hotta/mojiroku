//! Remember the calendar prompt choice for a recurring event (#500).
//!
//! Stored in app_data_dir/calendar-choices.json beside settings.json, outside Settings: an open
//! Settings screen writes its whole struct back and would undo a newer choice.

use super::EventKind;
use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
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

/// A series with its choice, for the frontend.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SavedChoice {
    pub series: String,
    pub title: String,
    pub choice: Choice,
}

/// The saved choices, or none if there is no file yet. A file that cannot be read is an error, so
/// that the next save does not replace choices nobody has seen.
pub fn load(data_dir: &Path) -> Result<Choices> {
    let unreadable =
        |e: String| CoreError::Calendar(format!("error.calendar.choices_unreadable: {e}"));
    match std::fs::read(data_dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| unreadable(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Choices::new()),
        Err(e) => Err(unreadable(e.to_string())),
    }
}

/// Write a new file and rename it over the old one.
fn save(data_dir: &Path, choices: &Choices) -> Result<()> {
    let path = data_dir.join(FILE);
    let tmp = path.with_extension("json.tmp");
    // Synced before the rename, so a crash cannot leave an empty file that `load` refuses.
    let written = serde_json::to_vec_pretty(choices)
        .map_err(std::io::Error::from)
        .and_then(|json| {
            std::fs::create_dir_all(data_dir)?;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
            std::fs::rename(&tmp, &path)
        });
    written.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        CoreError::Io(e.to_string())
    })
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
    let mut choices = load(data_dir)?;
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
    let series = check_series(series)?;
    let mut choices = load(data_dir)?;
    match choices.remove(series) {
        Some(_) => save(data_dir, &choices),
        None => Ok(()),
    }
}

/// Every saved choice, newest first. The user can see and remove each title the app keeps.
pub fn list(data_dir: &Path) -> Result<Vec<SavedChoice>> {
    let mut saved: Vec<_> = load(data_dir)?.into_iter().collect();
    saved.sort_by_key(|(_, e)| std::cmp::Reverse(e.order));
    let event = |(series, e): (String, Entry)| SavedChoice {
        series,
        title: e.title,
        choice: e.choice,
    };
    Ok(saved.into_iter().map(event).collect())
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
    fn a_broken_file_is_kept() {
        let d = dir("broken");
        assert!(load(&d).unwrap().is_empty());
        std::fs::create_dir_all(&d).unwrap();
        // One entry of a later version makes the whole file unreadable.
        let broken = br#"{"s1":{"title":"Weekly","choice":"later","order":0}}"#;
        std::fs::write(d.join(FILE), broken).unwrap();
        let unreadable = |r: Result<()>| {
            let e = r.unwrap_err().to_string();
            assert!(e.contains("error.calendar.choices_unreadable"), "{e}");
        };
        unreadable(load(&d).map(|_| ()));
        unreadable(list(&d).map(|_| ()));
        unreadable(remember(&d, "s2", "1on1", "silent"));
        unreadable(forget(&d, "s1"));
        assert_eq!(std::fs::read(d.join(FILE)).unwrap(), broken);
    }

    #[test]
    fn remember_replaces_and_forget_removes() {
        let d = dir("replace");
        remember(&d, "s1", "Weekly", "silent").unwrap();
        remember(&d, "s2", "1on1", "silent").unwrap();
        remember(&d, "s3", "Standup", "online").unwrap();
        let titles = || -> Vec<_> { list(&d).unwrap().into_iter().map(|e| e.title).collect() };
        assert_eq!(titles(), ["Standup", "1on1", "Weekly"]);
        assert_eq!(list(&d).unwrap()[0].choice, Choice::Online);
        remember(&d, "s1", "Weekly sync", "in_person").unwrap();
        assert_eq!(load(&d).unwrap()["s1"].choice, Choice::InPerson);
        forget(&d, "s2").unwrap();
        assert_eq!(titles(), ["Weekly sync", "Standup"]);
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
        assert!(forget(&d, "").is_err() && load(&d).unwrap().is_empty());
    }

    #[test]
    fn keeps_at_most_200_and_drops_the_oldest() {
        let d = dir("limit");
        for i in 0..=MAX_CHOICES {
            remember(&d, &format!("s{i}"), "t", "silent").unwrap();
        }
        let choices = load(&d).unwrap();
        assert_eq!(choices.len(), MAX_CHOICES);
        assert!(!choices.contains_key("s0") && choices.contains_key("s1"));
    }

    #[test]
    fn prompt_kind_follows_the_saved_choice() {
        let d = dir("kind");
        remember(&d, "quiet", "t", "silent").unwrap();
        remember(&d, "call", "t", "online").unwrap();
        remember(&d, "room", "t", "in_person").unwrap();
        let choices = load(&d).unwrap();
        let (online, in_person) = (EventKind::Online, EventKind::InPerson);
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
