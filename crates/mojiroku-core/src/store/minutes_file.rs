//! The Markdown file that the app wrote for a recording (schema v19, ADR-0092), so that the next save
//! finds it and can tell whether somebody changed it.
use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS minutes_files (
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  folder       TEXT NOT NULL,
  name         TEXT NOT NULL,
  sha256       TEXT NOT NULL,
  PRIMARY KEY (recording_id, folder)
);
-- Not yet written, into whichever folder is chosen by then.
CREATE TABLE IF NOT EXISTS minutes_files_owed (
  recording_id TEXT PRIMARY KEY REFERENCES recordings(id) ON DELETE CASCADE,
  new_minutes  INTEGER NOT NULL  -- 0: only what a file that is there needs
);
"#;

#[derive(Debug, Clone, PartialEq)]
pub struct MinutesFile {
    pub name: String,
    /// Of the text as the app wrote it.
    pub sha256: String,
}

impl SqliteStore {
    /// The file that the app wrote for this recording in `folder`.
    pub fn minutes_file(&self, recording_id: &str, folder: &str) -> Result<Option<MinutesFile>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT name, sha256 FROM minutes_files
                 WHERE recording_id = ?1 AND folder = ?2",
                params![recording_id, folder],
                |r| {
                    Ok(MinutesFile {
                        name: r.get(0)?,
                        sha256: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    /// Does nothing when the recording was deleted meanwhile.
    pub fn set_minutes_file(
        &self,
        recording_id: &str,
        folder: &str,
        file: &MinutesFile,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO minutes_files (recording_id, folder, name, sha256)
             SELECT id, ?2, ?3, ?4 FROM recordings WHERE id = ?1
             ON CONFLICT(recording_id, folder) DO UPDATE SET
               name = excluded.name, sha256 = excluded.sha256",
            params![recording_id, folder, file.name, file.sha256],
        )?;
        Ok(())
    }

    /// Remembers that the file has to be written. New minutes stay new when an update follows them.
    pub fn owe_minutes_file(&self, recording_id: &str, new_minutes: bool) -> Result<()> {
        self.conn().execute(
            "INSERT INTO minutes_files_owed (recording_id, new_minutes)
             SELECT id, ?2 FROM recordings WHERE id = ?1
             ON CONFLICT(recording_id) DO UPDATE SET
               new_minutes = MAX(new_minutes, excluded.new_minutes)",
            params![recording_id, new_minutes],
        )?;
        Ok(())
    }

    /// The recordings whose file has to be written, each with whether it has new minutes.
    pub fn owed_minutes_files(&self) -> Result<Vec<(String, bool)>> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT recording_id, new_minutes FROM minutes_files_owed ORDER BY rowid")?;
        let owed = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(owed.collect::<rusqlite::Result<_>>()?)
    }

    /// The file was written, or needs nothing. Without a recording: none is wanted any more.
    pub fn clear_owed_minutes_files(&self, recording_id: Option<&str>) -> Result<()> {
        self.conn().execute(
            "DELETE FROM minutes_files_owed WHERE ?1 IS NULL OR recording_id = ?1",
            params![recording_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_remembered_until_its_recording_goes_and_v18_gets_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        let rec = Recording {
            id: "r".into(),
            source_type: SourceType::Mic,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-29T00:00:00Z".into(),
        };
        let transcript = Transcript {
            language: None,
            segments: vec![],
        };
        let file = |name: &str| MinutesFile {
            name: name.into(),
            sha256: "0".into(),
        };
        {
            let s = SqliteStore::open(&path).unwrap();
            s.save_recording(&rec, &transcript, &[]).unwrap();
            s.set_note("r", "メモ").unwrap();
            s.conn()
                .execute_batch("DROP TABLE minutes_files; DROP TABLE minutes_files_owed; PRAGMA user_version=18;")
                .unwrap();
        }
        let s = SqliteStore::open(&path).unwrap();
        assert_eq!(s.note("r").unwrap(), "メモ");
        assert_eq!(s.minutes_file("r", "/notes").unwrap(), None);
        for name in ["a.md", "b.md"] {
            s.set_minutes_file("r", "/notes", &file(name)).unwrap();
            assert_eq!(s.minutes_file("r", "/notes").unwrap(), Some(file(name)));
        }
        // Each folder has its own file, also after a change to another folder and back.
        s.set_minutes_file("r", "/other", &file("c.md")).unwrap();
        assert_eq!(s.minutes_file("r", "/notes").unwrap(), Some(file("b.md")));

        // New minutes stay new until they are written.
        assert!(s.owed_minutes_files().unwrap().is_empty());
        s.owe_minutes_file("r", false).unwrap();
        assert_eq!(s.owed_minutes_files().unwrap(), [("r".into(), false)]);
        s.owe_minutes_file("r", true).unwrap();
        s.owe_minutes_file("r", false).unwrap();
        assert_eq!(s.owed_minutes_files().unwrap(), [("r".into(), true)]);
        s.clear_owed_minutes_files(Some("other")).unwrap();
        assert_eq!(s.owed_minutes_files().unwrap().len(), 1);
        s.clear_owed_minutes_files(Some("r")).unwrap();
        assert!(s.owed_minutes_files().unwrap().is_empty());
        s.owe_minutes_file("r", true).unwrap();
        s.clear_owed_minutes_files(None).unwrap();
        assert!(s.owed_minutes_files().unwrap().is_empty());
        s.owe_minutes_file("r", true).unwrap();

        s.delete_recording("r").unwrap();
        assert!(s.owed_minutes_files().unwrap().is_empty());
        s.owe_minutes_file("r", true).unwrap();
        assert!(s.owed_minutes_files().unwrap().is_empty());
        s.set_minutes_file("r", "/notes", &file("a.md")).unwrap();
        s.save_recording(&rec, &transcript, &[]).unwrap();
        assert_eq!(s.minutes_file("r", "/notes").unwrap(), None);
    }
}
