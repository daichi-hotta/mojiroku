//! Lines whose speaker the user corrected by hand (schema v11, Issue #332, part of #19).
//! A row lives until the lines are replaced (`replace_transcript` / `replace_speaker_assignments`).
use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS speaker_corrections (
  recording_id TEXT    NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  idx          INTEGER NOT NULL,
  predicted    TEXT,
  corrected    TEXT,
  corrected_at TEXT    NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (recording_id, idx)
);
"#;

/// One corrected line. `predicted` is its speaker before the first correction, `corrected`
/// the speaker the user chose. `None` means no speaker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeakerCorrection {
    pub idx: u32,
    pub predicted: Option<String>,
    pub corrected: Option<String>,
    pub corrected_at: String,
}

/// Record that line `idx` moved from `before` to `corrected`. Call it in the transaction that
/// changes the line, and only when the speaker actually changes. Going back to the predicted
/// speaker deletes the row; a later correction keeps the first `predicted`.
pub(super) fn record(
    conn: &Connection,
    recording_id: &str,
    idx: u32,
    before: Option<&str>,
    corrected: Option<&str>,
) -> Result<()> {
    let predicted: Option<String> = conn
        .query_row(
            "SELECT predicted FROM speaker_corrections WHERE recording_id = ?1 AND idx = ?2",
            params![recording_id, idx],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| before.map(str::to_string));
    if predicted.as_deref() == corrected {
        conn.execute(
            "DELETE FROM speaker_corrections WHERE recording_id = ?1 AND idx = ?2",
            params![recording_id, idx],
        )?;
    } else {
        conn.execute(
            "INSERT INTO speaker_corrections (recording_id, idx, predicted, corrected)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (recording_id, idx)
             DO UPDATE SET corrected = excluded.corrected, corrected_at = datetime('now')",
            params![recording_id, idx, predicted, corrected],
        )?;
    }
    Ok(())
}

/// Drop every row of a recording: after its lines are replaced, the rows describe nothing.
pub(super) fn clear(conn: &Connection, recording_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM speaker_corrections WHERE recording_id = ?1",
        params![recording_id],
    )?;
    Ok(())
}

impl SqliteStore {
    /// The corrected lines of a recording, in `idx` order.
    pub fn speaker_corrections(&self, recording_id: &str) -> Result<Vec<SpeakerCorrection>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT idx, predicted, corrected, corrected_at FROM speaker_corrections
              WHERE recording_id = ?1 ORDER BY idx",
        )?;
        let rows = stmt
            .query_map(params![recording_id], |r| {
                Ok(SpeakerCorrection {
                    idx: r.get(0)?,
                    predicted: r.get(1)?,
                    corrected: r.get(2)?,
                    corrected_at: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speaker(id: &str) -> Speaker {
        Speaker {
            id: id.into(),
            label: format!("話者{}", &id[1..]),
            display_name: None,
        }
    }

    /// r1: lines S1, S2, S1 with speakers S1 and S2.
    fn store() -> SqliteStore {
        seed(SqliteStore::open_in_memory().unwrap())
    }

    fn seed(s: SqliteStore) -> SqliteStore {
        let segments = ["S1", "S2", "S1"]
            .iter()
            .enumerate()
            .map(|(i, id)| Segment {
                idx: i as u32,
                start_ms: i as u64 * 1000,
                end_ms: i as u64 * 1000 + 1000,
                text: format!("発言{i}"),
                speaker_id: Some(id.to_string()),
            })
            .collect();
        let rec = Recording {
            id: "r1".into(),
            source_type: SourceType::File,
            title: None,
            duration_ms: 3000,
            sample_rate: 16000,
            created_at: "2026-12-22T10:00:00Z".into(),
        };
        let t = Transcript {
            language: Some("ja".into()),
            segments,
        };
        s.save_recording(&rec, &t, &[speaker("S1"), speaker("S2")])
            .unwrap();
        s
    }

    fn rows(s: &SqliteStore) -> Vec<(u32, Option<String>, Option<String>)> {
        s.speaker_corrections("r1")
            .unwrap()
            .into_iter()
            .map(|c| (c.idx, c.predicted, c.corrected))
            .collect()
    }

    fn some(id: &str) -> Option<String> {
        Some(id.into())
    }

    #[test]
    fn a_correction_records_the_predicted_and_chosen_speaker_in_idx_order() {
        let s = store();
        s.set_segment_speaker("r1", 2, Some("S2")).unwrap();
        s.set_segment_speaker("r1", 0, None).unwrap();
        let sp = s
            .set_segment_new_speaker("r1", 1, crate::lang::Lang::Ja)
            .unwrap();
        assert_eq!(
            rows(&s),
            vec![
                (0, some("S1"), None),
                (1, some("S2"), Some(sp.id)),
                (2, some("S1"), some("S2")),
            ]
        );
    }

    #[test]
    fn a_second_correction_keeps_predicted_and_going_back_deletes_the_row() {
        let s = store();
        s.set_segment_speaker("r1", 1, Some("S1")).unwrap();
        s.set_segment_speaker("r1", 1, None).unwrap();
        assert_eq!(rows(&s), vec![(1, some("S2"), None)]);
        s.set_segment_speaker("r1", 1, Some("S2")).unwrap();
        assert!(rows(&s).is_empty());
    }

    #[test]
    fn choosing_the_current_speaker_changes_nothing() {
        let s = store();
        s.set_segment_speaker("r1", 0, Some("S1")).unwrap();
        assert!(rows(&s).is_empty());
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        let before = s.speaker_corrections("r1").unwrap();
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        assert_eq!(s.speaker_corrections("r1").unwrap(), before);
    }

    #[test]
    fn replacing_the_lines_or_deleting_the_recording_drops_the_rows() {
        let s = store();
        let detail = s.get_recording_detail("r1").unwrap().unwrap();
        let speakers = vec![speaker("S1"), speaker("S2")];

        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        s.replace_transcript("r1", &detail.transcript, &speakers)
            .unwrap();
        assert!(rows(&s).is_empty());

        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        s.replace_speaker_assignments("r1", &detail.transcript, &speakers, &[], "m", &[])
            .unwrap();
        assert!(rows(&s).is_empty());

        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        s.delete_recording("r1").unwrap();
        let n: i64 = s
            .conn()
            .query_row("SELECT COUNT(*) FROM speaker_corrections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn migration_from_v10_keeps_recordings_and_adds_no_rows() {
        let path = std::env::temp_dir().join(format!(
            "mojiroku-speaker-corrections-{}.db",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let before = {
            let s = seed(SqliteStore::open(&path).unwrap());
            s.conn()
                .execute_batch("DROP TABLE speaker_corrections; PRAGMA user_version=10;")
                .unwrap();
            serde_json::to_value(s.get_recording_detail("r1").unwrap()).unwrap()
        };
        {
            let s = SqliteStore::open(&path).unwrap();
            let after = serde_json::to_value(s.get_recording_detail("r1").unwrap()).unwrap();
            assert_eq!(after, before);
            assert!(rows(&s).is_empty());
            s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
            assert_eq!(rows(&s), vec![(0, some("S1"), some("S2"))]);
        }
        let _ = std::fs::remove_file(path);
    }
}
