//! The Markdown file that the app wrote for a recording (schema v19, ADR-0092), so that the next save
//! finds it and can tell whether somebody changed it.
use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS minutes_files (
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  folder       TEXT NOT NULL,
  name         TEXT NOT NULL DEFAULT '',  -- '' while no file was written
  sha256       TEXT NOT NULL DEFAULT '',
  owed         INTEGER NOT NULL DEFAULT 0,  -- 1: new minutes could not be written
  PRIMARY KEY (recording_id, folder)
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
                 WHERE recording_id = ?1 AND folder = ?2 AND name <> ''",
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

    /// Does nothing when the recording was deleted meanwhile. The file is no longer owed.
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
               name = excluded.name, sha256 = excluded.sha256, owed = 0",
            params![recording_id, folder, file.name, file.sha256],
        )?;
        Ok(())
    }

    /// Remembers that new minutes still have to get into `folder`, or that they no longer do.
    pub fn set_minutes_file_owed(
        &self,
        recording_id: &str,
        folder: &str,
        owed: bool,
    ) -> Result<()> {
        self.conn().execute(
            "INSERT INTO minutes_files (recording_id, folder, owed)
             SELECT id, ?2, ?3 FROM recordings WHERE id = ?1
             ON CONFLICT(recording_id, folder) DO UPDATE SET owed = excluded.owed",
            params![recording_id, folder, owed],
        )?;
        Ok(())
    }

    /// The recordings whose new minutes did not get into `folder`.
    pub fn owed_minutes_files(&self, folder: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT recording_id FROM minutes_files WHERE folder = ?1 AND owed = 1 ORDER BY rowid",
        )?;
        let ids = stmt.query_map(params![folder], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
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
                .execute_batch("DROP TABLE minutes_files; PRAGMA user_version=18;")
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

        // A file that could not be written stays owed until it is.
        s.set_minutes_file_owed("r", "/disk", true).unwrap();
        s.set_minutes_file_owed("r", "/notes", true).unwrap();
        assert_eq!(s.minutes_file("r", "/disk").unwrap(), None);
        assert_eq!(s.minutes_file("r", "/notes").unwrap(), Some(file("b.md")));
        assert_eq!(s.owed_minutes_files("/disk").unwrap(), ["r"]);
        s.set_minutes_file("r", "/disk", &file("d.md")).unwrap();
        s.set_minutes_file_owed("r", "/notes", false).unwrap();
        for folder in ["/disk", "/notes", "/other"] {
            assert!(s.owed_minutes_files(folder).unwrap().is_empty());
        }

        s.delete_recording("r").unwrap();
        s.set_minutes_file_owed("r", "/notes", true).unwrap();
        assert!(s.owed_minutes_files("/notes").unwrap().is_empty());
        s.set_minutes_file("r", "/notes", &file("a.md")).unwrap();
        s.save_recording(&rec, &transcript, &[]).unwrap();
        assert_eq!(s.minutes_file("r", "/notes").unwrap(), None);
    }
}
