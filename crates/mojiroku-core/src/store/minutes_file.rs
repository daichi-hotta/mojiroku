//! The Markdown file that the app wrote for a recording (schema v19, ADR-0092), so that the next save
//! finds it and can tell whether somebody changed it, and what is still to be written (v20).
use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS minutes_files (
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  folder       TEXT NOT NULL,
  name         TEXT NOT NULL,
  sha256       TEXT NOT NULL,
  PRIMARY KEY (recording_id, folder)
);
"#;

/// v20. No release had the table of v19, which could not tell the folders and the changes apart.
pub(super) const OWED_DDL: &str = r#"
DROP TABLE IF EXISTS minutes_files_owed;
CREATE TABLE minutes_files_owed (
  revision     INTEGER PRIMARY KEY AUTOINCREMENT,  -- a later change has a higher one, never used before
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  folder       TEXT NOT NULL,  -- whose file needs an update; '': new minutes, for the folder chosen by then
  UNIQUE (recording_id, folder)
);
"#;

#[derive(Debug, Clone, PartialEq)]
pub struct MinutesFile {
    pub name: String,
    /// Of the text as the app wrote it.
    pub sha256: String,
}

/// A recording whose file has to be written.
#[derive(Debug, Clone, PartialEq)]
pub struct OwedFile {
    pub recording_id: String,
    /// The last change so far.
    pub revision: i64,
    /// The name of the file that is there.
    pub name: Option<String>,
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

    /// Remembers that every file of the recording needs an update, whichever folder it is in, and with
    /// `new_minutes` that the folder chosen by then has to have a file. New minutes that are owed already
    /// count as changed too: their first file may be on its way with the text from before.
    pub fn owe_minutes_file(&self, recording_id: &str, new_minutes: bool) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO minutes_files_owed (recording_id, folder)
             SELECT recording_id, folder FROM minutes_files WHERE recording_id = ?1
             UNION ALL
             SELECT id, '' FROM recordings WHERE id = ?1 AND (?2 OR EXISTS (
               SELECT 1 FROM minutes_files_owed WHERE recording_id = ?1 AND folder = ''))",
            params![recording_id, new_minutes],
        )?;
        Ok(())
    }

    /// What has to be written into `folder`, the oldest change first.
    pub fn owed_minutes_files(&self, folder: &str) -> Result<Vec<OwedFile>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT o.recording_id, MAX(o.revision), f.name
             FROM minutes_files_owed o
             LEFT JOIN minutes_files f ON f.recording_id = o.recording_id AND f.folder = ?1
             WHERE o.folder IN ('', ?1)
             GROUP BY o.recording_id ORDER BY 2",
        )?;
        let owed = stmt.query_map([folder], |r| {
            Ok(OwedFile {
                recording_id: r.get(0)?,
                revision: r.get(1)?,
                name: r.get(2)?,
            })
        })?;
        Ok(owed.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether the changes up to `revision` brought new minutes that are in no file yet.
    pub fn owes_new_minutes(&self, recording_id: &str, revision: i64) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM minutes_files_owed
             WHERE recording_id = ?1 AND folder = '' AND revision <= ?2)",
            params![recording_id, revision],
            |r| r.get(0),
        )?)
    }

    /// `folder` has the recording as it was at `revision`. What changed later stays owed.
    pub fn minutes_file_written(
        &self,
        recording_id: &str,
        folder: &str,
        revision: i64,
    ) -> Result<()> {
        self.conn().execute(
            "DELETE FROM minutes_files_owed
             WHERE recording_id = ?1 AND folder IN ('', ?2) AND revision <= ?3",
            params![recording_id, folder, revision],
        )?;
        Ok(())
    }

    /// No folder is wanted any more. Files that are there still get their updates if it is chosen again.
    pub fn forget_new_minutes_files(&self) -> Result<()> {
        self.conn()
            .execute("DELETE FROM minutes_files_owed WHERE folder = ''", [])?;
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

        let owed = |folder: &str| -> Vec<(i64, Option<String>)> {
            let owed = s.owed_minutes_files(folder).unwrap();
            owed.into_iter().map(|o| (o.revision, o.name)).collect()
        };
        // An update is owed to the files that are there, each on its own.
        assert!(owed("/notes").is_empty());
        s.owe_minutes_file("r", false).unwrap();
        assert!(owed("/new").is_empty());
        let (first, name) = owed("/notes").remove(0);
        assert_eq!(name.as_deref(), Some("b.md"));
        assert!(!s.owes_new_minutes("r", first).unwrap());
        s.minutes_file_written("r", "/notes", first).unwrap();
        assert!(owed("/notes").is_empty());
        assert_eq!(owed("/other").len(), 1);

        // New minutes go into any folder, and stay new when an update follows them.
        s.owe_minutes_file("r", true).unwrap();
        s.owe_minutes_file("r", false).unwrap();
        let (second, name) = owed("/new").remove(0);
        assert_eq!(name, None);
        assert!(second > first);
        assert!(s.owes_new_minutes("r", second).unwrap());
        // A change during the writing of the first file stays owed, also one without new minutes.
        s.owe_minutes_file("r", false).unwrap();
        assert!(!s.owes_new_minutes("r", second).unwrap());
        s.minutes_file_written("r", "/new", second).unwrap();
        let (third, _) = owed("/new").remove(0);
        s.minutes_file_written("r", "/new", third).unwrap();
        assert!(owed("/new").is_empty());
        assert_eq!(owed("/notes").len(), 1);

        s.owe_minutes_file("r", true).unwrap();
        s.forget_new_minutes_files().unwrap();
        assert!(owed("/new").is_empty());
        assert_eq!(owed("/notes").len(), 1);
        s.owe_minutes_file("r", true).unwrap();

        s.delete_recording("r").unwrap();
        assert!(owed("/notes").is_empty());
        s.owe_minutes_file("r", true).unwrap();
        assert!(owed("/notes").is_empty());
        s.set_minutes_file("r", "/notes", &file("a.md")).unwrap();
        s.save_recording(&rec, &transcript, &[]).unwrap();
        assert_eq!(s.minutes_file("r", "/notes").unwrap(), None);
    }
}
