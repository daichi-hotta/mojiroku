//! Translations of transcript lines (ADR-0062). A row belongs to the exact text of a line, not
//! to its index, so renumbered lines keep it and a repeated line is translated once.

use super::*;
use std::collections::HashSet;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS segment_translations (
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  target       TEXT NOT NULL CHECK (target IN ('ja', 'en')),
  source_text  TEXT NOT NULL,
  translation  TEXT NOT NULL,
  PRIMARY KEY (recording_id, target, source_text)
);
"#;

/// Longest line, in bytes, that is sent for translation (as live translation).
const MAX_SOURCE_BYTES: usize = 4096;

/// A line of the transcript and its translation into one language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentTranslation {
    pub source_text: String,
    pub translation: String,
}

/// Deletes the translations whose source text is no longer in the transcript. Called by every
/// write that changes the text of `segments`, in its own transaction.
pub(super) fn prune(tx: &rusqlite::Transaction<'_>, recording_id: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM segment_translations
          WHERE recording_id = ?1
            AND source_text NOT IN (SELECT text FROM segments WHERE recording_id = ?1)",
        params![recording_id],
    )?;
    Ok(())
}

fn check_target(target: &str) -> Result<()> {
    if matches!(target, "ja" | "en") {
        Ok(())
    } else {
        Err(CoreError::Db(format!(
            "Invalid translation target {target}"
        )))
    }
}

impl SqliteStore {
    /// The texts of the lines without a translation into `target`, in transcript order, each
    /// text once. Empty lines and lines over 4096 bytes are left out.
    pub fn untranslated_texts(&self, recording_id: &str, target: &str) -> Result<Vec<String>> {
        check_target(target)?;
        let conn = self.conn();
        let mut statement = conn.prepare(
            "SELECT s.text FROM segments s
              WHERE s.recording_id = ?1
                AND NOT EXISTS (SELECT 1 FROM segment_translations t
                                 WHERE t.recording_id = ?1 AND t.target = ?2
                                   AND t.source_text = s.text)
              ORDER BY s.idx",
        )?;
        let texts = statement
            .query_map(params![recording_id, target], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut seen = HashSet::new();
        Ok(texts
            .into_iter()
            .filter(|t| !t.trim().is_empty() && t.len() <= MAX_SOURCE_BYTES)
            .filter(|t| seen.insert(t.clone()))
            .collect())
    }

    /// Saves one translation. Returns `false` and saves nothing when the transcript no longer
    /// has `source_text` (a correction or a new transcript arrived during the run).
    pub fn save_segment_translation(
        &self,
        recording_id: &str,
        target: &str,
        source_text: &str,
        translation: &str,
    ) -> Result<bool> {
        check_target(target)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let present = tx
            .query_row(
                "SELECT 1 FROM segments WHERE recording_id = ?1 AND text = ?2 LIMIT 1",
                params![recording_id, source_text],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !present {
            return Ok(false);
        }
        tx.execute(
            "INSERT OR REPLACE INTO segment_translations
               (recording_id, target, source_text, translation)
             VALUES (?1, ?2, ?3, ?4)",
            params![recording_id, target, source_text, translation],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// All pairs of source text and translation into `target`.
    pub fn list_segment_translations(
        &self,
        recording_id: &str,
        target: &str,
    ) -> Result<Vec<SegmentTranslation>> {
        check_target(target)?;
        let conn = self.conn();
        let mut statement = conn.prepare(
            "SELECT source_text, translation FROM segment_translations
              WHERE recording_id = ?1 AND target = ?2 ORDER BY rowid",
        )?;
        let rows = statement.query_map(params![recording_id, target], |r| {
            Ok(SegmentTranslation {
                source_text: r.get(0)?,
                translation: r.get(1)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript(texts: &[&str]) -> Transcript {
        let segment = |(i, text): (usize, &&str)| Segment {
            idx: i as u32,
            start_ms: i as u64 * 1000,
            end_ms: i as u64 * 1000 + 900,
            text: text.to_string(),
            speaker_id: None,
        };
        let segments = texts.iter().enumerate().map(segment).collect();
        Transcript {
            language: Some("ja".into()),
            segments,
        }
    }

    fn save_to(store: &SqliteStore, texts: &[&str]) {
        let rec = Recording {
            id: "r".into(),
            source_type: SourceType::File,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-22T00:00:00Z".into(),
        };
        store.save_recording(&rec, &transcript(texts), &[]).unwrap();
    }

    fn store(texts: &[&str]) -> SqliteStore {
        let store = SqliteStore::open_in_memory().unwrap();
        save_to(&store, texts);
        store
    }

    fn save(s: &SqliteStore, recording_id: &str, src: &str, tr: &str) -> bool {
        s.save_segment_translation(recording_id, "en", src, tr)
            .unwrap()
    }

    fn sources(store: &SqliteStore) -> Vec<String> {
        let mut s: Vec<String> = store
            .list_segment_translations("r", "en")
            .unwrap()
            .into_iter()
            .map(|t| t.source_text)
            .collect();
        s.sort();
        s
    }

    #[test]
    fn untranslated_texts_are_ordered_unique_and_skip_empty_and_long_lines() {
        let long = "あ".repeat(1366); // 4098 bytes
        let s = store(&["はい", "  ", "議題", "はい", &long, "以上"]);
        assert_eq!(
            s.untranslated_texts("r", "en").unwrap(),
            vec!["はい", "議題", "以上"]
        );
        assert!(save(&s, "r", "議題", "Agenda"));
        assert_eq!(
            s.untranslated_texts("r", "en").unwrap(),
            vec!["はい", "以上"]
        );
        assert_eq!(s.untranslated_texts("r", "ja").unwrap().len(), 3);
        assert!(s.untranslated_texts("r", "fr").is_err());
        assert_eq!(
            s.list_segment_translations("r", "en").unwrap(),
            vec![SegmentTranslation {
                source_text: "議題".into(),
                translation: "Agenda".into()
            }]
        );
    }

    #[test]
    fn save_refuses_a_text_the_transcript_no_longer_has() {
        let s = store(&["はい"]);
        assert!(!save(&s, "r", "いいえ", "No"));
        assert!(!save(&s, "x", "はい", "Yes"));
        assert!(s.save_segment_translation("r", "de", "はい", "Ja").is_err());
        assert!(sources(&s).is_empty());
    }

    #[test]
    fn correcting_a_line_drops_only_texts_that_left_the_transcript() {
        let s = store(&["はい", "議題", "はい"]);
        assert!(save(&s, "r", "はい", "Yes") && save(&s, "r", "議題", "Agenda"));
        // Another line still says yes, so its translation stays.
        assert!(s.update_segment_text("r", 0, "了解").unwrap());
        assert_eq!(sources(&s), vec!["はい", "議題"]);
        assert!(s.update_segment_text("r", 1, "次へ").unwrap());
        assert_eq!(sources(&s), vec!["はい"]);
    }

    #[test]
    fn a_new_transcript_keeps_unchanged_texts_and_speakers_do_not_touch_them() {
        let s = store(&["はい", "議題"]);
        assert!(save(&s, "r", "はい", "Yes") && save(&s, "r", "議題", "Agenda"));
        let mut t = transcript(&["前置き", "はい"]);
        s.replace_transcript("r", &t, &[]).unwrap();
        assert_eq!(sources(&s), vec!["はい"]);

        let speaker = Speaker {
            id: "S1".into(),
            label: "話者1".into(),
            display_name: None,
        };
        t.segments[1].speaker_id = Some("S1".into());
        s.replace_speaker_assignments("r", &t, &[speaker], &[], "m", &[])
            .unwrap();
        s.set_segment_speaker("r", 1, None).unwrap();
        assert_eq!(sources(&s), vec!["はい"]);

        s.delete_recording("r").unwrap();
        assert!(sources(&s).is_empty());
    }

    #[test]
    fn migration_from_v13_keeps_data_and_adds_the_table() {
        let path = std::env::temp_dir().join(format!(
            "mojiroku-segment-translations-{}.db",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        {
            let s = SqliteStore::open(&path).unwrap();
            save_to(&s, &["はい"]);
            s.conn()
                .execute_batch("DROP TABLE segment_translations; PRAGMA user_version=13;")
                .unwrap();
        }
        {
            let s = SqliteStore::open(&path).unwrap();
            let d = s.get_recording_detail("r").unwrap().unwrap();
            assert_eq!(d.transcript.segments[0].text, "はい");
            assert!(save(&s, "r", "はい", "Yes"));
            let v: i64 = s
                .conn()
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, SCHEMA_VERSION);
        }
        let _ = std::fs::remove_file(path);
    }
}
