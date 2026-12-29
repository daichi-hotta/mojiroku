//! The people who took part in a recording (schema v15, Issue #489, part of #481). A list
//! limits the automatic speaker names to the people on it and the user (#545, ADR-0058). Whisper gets
//! the names as terms (#481, ADR-0059). A name on it never becomes a speaker by itself.
use std::collections::HashSet;

use icu_normalizer::ComposingNormalizerBorrowed;

use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS recording_participants (
  recording_id TEXT    NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  idx          INTEGER NOT NULL,
  name         TEXT    NOT NULL,
  PRIMARY KEY (recording_id, idx)
);
"#;

/// Most names a recording keeps.
const MAX_PARTICIPANTS: usize = 30;
/// Most characters of one name.
const MAX_PARTICIPANT_CHARS: usize = 50;

/// Characters without a look that text copied from a chat or a calendar can hold: soft hyphen,
/// zero-width space, word joiner, byte order mark, and the marks that set a direction.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{AD}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}

/// A name without invisible characters, on one line and without spaces around it.
pub(super) fn clean_name(name: &str) -> String {
    let visible: String = name
        .chars()
        .filter(|c| !is_invisible(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    visible.trim().to_string()
}

/// What two names are compared by: the name after `clean_name`, NFKC and lower case.
pub(crate) fn name_key(name: &str) -> String {
    ComposingNormalizerBorrowed::new_nfkc()
        .normalize(&clean_name(name))
        .to_lowercase()
}

/// What tells whether two names mean one person: [`name_key`] without spaces, because 「佐藤 花子」 and
/// 「佐藤花子」 do.
pub fn person_key(name: &str) -> String {
    name_key(name).replace(' ', "")
}

/// Trims the names and drops empty ones and repeats (the same [`name_key`]; the
/// first stays). More than 30 names, a name over 50 characters or a name with an `@` (so that a
/// mail address never gets in) is an error; nothing is cut.
pub fn clean_participants(names: &[String]) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let mut cleaned = Vec::new();
    for name in names.iter().map(|name| clean_name(name)) {
        if name.is_empty() {
            continue;
        }
        let key = name_key(&name);
        if key.contains('@') {
            return Err(CoreError::Db("error.participant.email".into()));
        }
        if name.chars().count() > MAX_PARTICIPANT_CHARS {
            return Err(CoreError::Db("error.participant.too_long".into()));
        }
        if seen.insert(key) {
            cleaned.push(name);
        }
    }
    if cleaned.len() > MAX_PARTICIPANTS {
        return Err(CoreError::Db("error.participant.too_many".into()));
    }
    Ok(cleaned)
}

impl SqliteStore {
    /// Replaces the whole list of `recording_id` in one transaction and returns the cleaned list.
    /// A recording that is gone is an error, also for an empty list.
    pub fn set_participants(&self, recording_id: &str, names: &[String]) -> Result<Vec<String>> {
        let names = clean_participants(names)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM recordings WHERE id = ?1)",
            params![recording_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(CoreError::Db("error.recording.not_found".into()));
        }
        tx.execute(
            "DELETE FROM recording_participants WHERE recording_id = ?1",
            params![recording_id],
        )?;
        for (idx, name) in names.iter().enumerate() {
            tx.execute(
                "INSERT INTO recording_participants (recording_id, idx, name) VALUES (?1, ?2, ?3)",
                params![recording_id, idx as i64, name],
            )?;
        }
        tx.commit()?;
        Ok(names)
    }

    /// The names in their order, empty for a recording without a list.
    pub fn participants(&self, recording_id: &str) -> Result<Vec<String>> {
        read_participants(&self.conn(), recording_id)
    }
}

/// [`SqliteStore::participants`] for a caller that already holds the connection or a transaction.
pub(super) fn read_participants(conn: &Connection, recording_id: &str) -> Result<Vec<String>> {
    let mut statement = conn
        .prepare("SELECT name FROM recording_participants WHERE recording_id = ?1 ORDER BY idx")?;
    let names = statement.query_map(params![recording_id], |r| r.get(0))?;
    names
        .collect::<std::result::Result<Vec<String>, _>>()
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    fn save_recording(store: &SqliteStore) {
        let rec = Recording {
            id: "r".into(),
            source_type: SourceType::Mic,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-24T00:00:00Z".into(),
        };
        let transcript = Transcript {
            language: Some("ja".into()),
            segments: vec![],
        };
        store.save_recording(&rec, &transcript, &[]).unwrap();
    }

    fn key(result: Result<Vec<String>>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn cleaning_trims_and_drops_empty_and_repeated_names() {
        let cleaned =
            clean_participants(&names(&[" 佐藤 ", "", "  ", "Ａｌｉｃｅ", "alice", "佐藤"]));
        assert_eq!(cleaned.unwrap(), names(&["佐藤", "Ａｌｉｃｅ"]));
    }

    #[test]
    fn cleaning_removes_characters_that_nobody_sees() {
        let copied = names(&[
            "\u{200B}",
            "\u{FEFF}Kim\u{200B}",
            "Kim",
            "\u{202A}Lee\u{202C}",
            "A\nB\t",
        ]);
        assert_eq!(
            clean_participants(&copied).unwrap(),
            names(&["Kim", "Lee", "A B"])
        );
        // The space between a Japanese family name and given name stays as typed.
        let wide = names(&["佐藤\u{3000}花子"]);
        assert_eq!(clean_participants(&wide).unwrap(), wide);
    }

    #[test]
    fn cleaning_refuses_long_names_mail_addresses_and_long_lists() {
        let long = "あ".repeat(MAX_PARTICIPANT_CHARS);
        let fits = std::slice::from_ref(&long);
        assert_eq!(clean_participants(fits).unwrap(), fits);
        let too_long = clean_participants(&[format!("{long}あ")]);
        assert!(key(too_long).ends_with("error.participant.too_long"));
        let mail = clean_participants(&names(&["sato@example.com"]));
        assert!(key(mail).ends_with("error.participant.email"));
        let fullwidth = clean_participants(&names(&["sato＠example.com"]));
        assert!(key(fullwidth).ends_with("error.participant.email"));
        let many: Vec<String> = (0..=MAX_PARTICIPANTS).map(|i| format!("p{i}")).collect();
        let count = |list: &[String]| clean_participants(list).unwrap().len();
        assert_eq!(count(&many[1..]), MAX_PARTICIPANTS);
        assert!(key(clean_participants(&many)).ends_with("error.participant.too_many"));
        // Repeats do not count towards the limit.
        let repeated = [&many[1..], &["P1".to_string()]].concat();
        assert_eq!(count(&repeated), MAX_PARTICIPANTS);
    }

    #[test]
    fn set_replaces_the_list_in_order_and_deletion_removes_it() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s);
        assert!(s.participants("r").unwrap().is_empty());
        assert_eq!(
            s.set_participants("r", &names(&["C", "A", "B"])).unwrap(),
            names(&["C", "A", "B"])
        );
        assert_eq!(s.participants("r").unwrap(), names(&["C", "A", "B"]));
        s.set_participants("r", &names(&["B", " D "])).unwrap();
        assert_eq!(s.participants("r").unwrap(), names(&["B", "D"]));
        // A bad list leaves the saved one as it was.
        assert!(s.set_participants("r", &names(&["a@b"])).is_err());
        assert_eq!(s.participants("r").unwrap(), names(&["B", "D"]));
        // A recording that is gone gets no list. A new one under the same ID starts without one.
        s.delete_recording("r").unwrap();
        for list in [&["E"][..], &[]] {
            assert!(
                key(s.set_participants("r", &names(list))).ends_with("error.recording.not_found")
            );
        }
        save_recording(&s);
        assert!(s.participants("r").unwrap().is_empty());
    }

    #[test]
    fn migration_from_v14_keeps_data_and_adds_the_table() {
        let path =
            std::env::temp_dir().join(format!("mojiroku-participants-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let s = SqliteStore::open(&path).unwrap();
            save_recording(&s);
            s.conn()
                .execute_batch("DROP TABLE recording_participants; PRAGMA user_version=14;")
                .unwrap();
        }
        {
            let s = SqliteStore::open(&path).unwrap();
            assert!(s.get_recording_detail("r").unwrap().is_some());
            assert!(s.participants("r").unwrap().is_empty());
            s.set_participants("r", &names(&["佐藤"])).unwrap();
            assert_eq!(s.participants("r").unwrap(), names(&["佐藤"]));
            let v: i64 = s
                .conn()
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, SCHEMA_VERSION);
        }
        let _ = std::fs::remove_file(path);
    }
}
