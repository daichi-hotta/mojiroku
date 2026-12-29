//! The Markdown file that the app wrote for a recording (schema v19, ADR-0092), so that the next save
//! finds it and can tell whether somebody changed it.
use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS minutes_files (
  recording_id TEXT PRIMARY KEY REFERENCES recordings(id) ON DELETE CASCADE,
  folder       TEXT NOT NULL,
  name         TEXT NOT NULL,
  sha256       TEXT NOT NULL
);
"#;

#[derive(Debug, Clone, PartialEq)]
pub struct MinutesFile {
    pub folder: String,
    pub name: String,
    /// Of the text as the app wrote it.
    pub sha256: String,
}

impl SqliteStore {
    pub fn minutes_file(&self, recording_id: &str) -> Result<Option<MinutesFile>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT folder, name, sha256 FROM minutes_files WHERE recording_id = ?1",
                params![recording_id],
                |r| {
                    Ok(MinutesFile {
                        folder: r.get(0)?,
                        name: r.get(1)?,
                        sha256: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Does nothing when the recording was deleted meanwhile.
    pub fn set_minutes_file(&self, recording_id: &str, file: &MinutesFile) -> Result<()> {
        self.conn().execute(
            "INSERT INTO minutes_files (recording_id, folder, name, sha256)
             SELECT id, ?2, ?3, ?4 FROM recordings WHERE id = ?1
             ON CONFLICT(recording_id) DO UPDATE SET
               folder = excluded.folder, name = excluded.name, sha256 = excluded.sha256",
            params![recording_id, file.folder, file.name, file.sha256],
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
            folder: "/notes".into(),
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
        assert_eq!(s.minutes_file("r").unwrap(), None);
        for name in ["a.md", "b.md"] {
            s.set_minutes_file("r", &file(name)).unwrap();
            assert_eq!(s.minutes_file("r").unwrap(), Some(file(name)));
        }
        s.delete_recording("r").unwrap();
        s.set_minutes_file("r", &file("a.md")).unwrap();
        s.save_recording(&rec, &transcript, &[]).unwrap();
        assert_eq!(s.minutes_file("r").unwrap(), None);
    }
}
