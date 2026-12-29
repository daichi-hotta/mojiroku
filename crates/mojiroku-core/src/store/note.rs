//! What the user wrote by hand to a recording (schema v18, Issue #644). It stays on this computer: only
//! the app and its own search read it, no AI, no MCP client and no export.
use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS recording_notes (
  recording_id TEXT PRIMARY KEY REFERENCES recordings(id) ON DELETE CASCADE,
  content      TEXT NOT NULL,
  updated_at   TEXT NOT NULL
);
"#;

/// Most characters of a note.
const MAX_NOTE_CHARS: usize = 20_000;

impl SqliteStore {
    /// The note of a recording, empty without one.
    pub fn note(&self, recording_id: &str) -> Result<String> {
        let content = self
            .conn()
            .query_row(
                "SELECT content FROM recording_notes WHERE recording_id = ?1",
                params![recording_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(content.unwrap_or_default())
    }

    /// Keeps the text as it was written. A text of only white space removes the note. A recording
    /// that is gone is an error, also for an empty text.
    pub fn set_note(&self, recording_id: &str, content: &str) -> Result<()> {
        if content.chars().count() > MAX_NOTE_CHARS {
            return Err(CoreError::Db("error.note.too_long".into()));
        }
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
        if content.trim().is_empty() {
            tx.execute(
                "DELETE FROM recording_notes WHERE recording_id = ?1",
                params![recording_id],
            )?;
        } else {
            tx.execute(
                "INSERT INTO recording_notes (recording_id, content, updated_at) VALUES (?1, ?2, datetime('now'))
                 ON CONFLICT(recording_id) DO UPDATE SET content = excluded.content, updated_at = excluded.updated_at",
                params![recording_id, content],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save_recording(store: &SqliteStore) {
        let rec = Recording {
            id: "r".into(),
            source_type: SourceType::Mic,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-29T00:00:00Z".into(),
        };
        let transcript = Transcript {
            language: Some("ja".into()),
            segments: vec![],
        };
        store.save_recording(&rec, &transcript, &[]).unwrap();
    }

    #[test]
    fn a_note_stays_as_written_and_white_space_removes_it() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s);
        assert_eq!(s.note("r").unwrap(), "");
        let text = "  価格をもう一度聞く\n\n- https://example.com\n";
        s.set_note("r", text).unwrap();
        assert_eq!(s.note("r").unwrap(), text);
        s.set_note("r", "短い").unwrap();
        assert_eq!(s.note("r").unwrap(), "短い");
        s.set_note("r", " \n\u{3000}").unwrap();
        assert_eq!(s.note("r").unwrap(), "");
        let rows: i64 = s
            .conn()
            .query_row("SELECT COUNT(*) FROM recording_notes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0);
    }

    #[test]
    fn a_note_that_is_too_long_changes_nothing() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s);
        let longest = "あ".repeat(MAX_NOTE_CHARS);
        s.set_note("r", &longest).unwrap();
        let error = s.set_note("r", &format!("{longest}い")).unwrap_err();
        assert!(error.to_string().ends_with("error.note.too_long"));
        assert_eq!(s.note("r").unwrap(), longest);
    }

    #[test]
    fn a_note_goes_with_its_recording_and_only_then() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s);
        s.set_note("r", "メモ").unwrap();
        // A new transcript replaces the old one.
        let again = Transcript {
            language: Some("en".into()),
            segments: vec![],
        };
        s.replace_transcript("r", &again, &[]).unwrap();
        assert_eq!(s.note("r").unwrap(), "メモ");
        s.delete_recording("r").unwrap();
        for text in ["後から", ""] {
            let error = s.set_note("r", text).unwrap_err();
            assert!(error.to_string().ends_with("error.recording.not_found"));
        }
        // A new one under the same ID starts without a note.
        save_recording(&s);
        assert_eq!(s.note("r").unwrap(), "");
    }

    #[test]
    fn migration_from_v17_keeps_data_and_adds_the_table() {
        let path = std::env::temp_dir().join(format!("mojiroku-note-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let s = SqliteStore::open(&path).unwrap();
            save_recording(&s);
            s.set_participants("r", &["佐藤".to_string()]).unwrap();
            s.conn()
                .execute_batch("DROP TABLE recording_notes; PRAGMA user_version=17;")
                .unwrap();
        }
        {
            let s = SqliteStore::open(&path).unwrap();
            assert!(s.get_recording_detail("r").unwrap().is_some());
            assert_eq!(s.participants("r").unwrap(), ["佐藤"]);
            assert_eq!(s.note("r").unwrap(), "");
            s.set_note("r", "メモ").unwrap();
            assert_eq!(s.note("r").unwrap(), "メモ");
            let v: i64 = s
                .conn()
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, SCHEMA_VERSION);
        }
        let _ = std::fs::remove_file(path);
    }
}
