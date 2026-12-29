//! Translations of transcript lines (ADR-0062). A row belongs to the exact text of a line, not
//! to its index, so renumbered lines keep it and a repeated line is translated once.

use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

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

/// How many lines before a line are sent with it, and how many bytes they have at most. The model
/// has 2048 tokens for everything.
const CONTEXT_LINES: usize = 3;
const MAX_CONTEXT_BYTES: usize = 1024;

/// A line of the transcript to translate, with the lines that were said just before it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UntranslatedLine {
    pub text: String,
    /// In transcript order. Empty for a text that the transcript has more than once, because all
    /// of these lines get the same translation.
    pub before: Vec<String>,
    /// How many passages had been removed when the line was read.
    #[serde(skip)]
    pub(crate) removals: u64,
}

/// A line of the transcript and its translation into one language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentTranslation {
    pub source_text: String,
    pub translation: String,
}

/// Deletes the translations whose source text is no longer in the transcript, and those whose
/// text became a repeated one: they may be made with the lines before the only line that had it
/// (ADR-0071). Called by every write that changes the text of `segments`, in its own
/// transaction. `corrected` is the new text of a corrected line, `None` a new transcript.
pub(super) fn prune(
    tx: &rusqlite::Transaction<'_>,
    recording_id: &str,
    corrected: Option<&str>,
) -> Result<()> {
    prune_gone(tx, recording_id)?;
    match corrected {
        // A third line with a text finds a translation that was made without other lines.
        Some(text) => tx.execute(
            "DELETE FROM segment_translations
              WHERE recording_id = ?1 AND source_text = ?2
                AND (SELECT COUNT(*) FROM segments WHERE recording_id = ?1 AND text = ?2) = 2",
            params![recording_id, text],
        )?,
        // The table does not say which of these were made alone, so all are made again.
        None => tx.execute(
            "DELETE FROM segment_translations
              WHERE recording_id = ?1
                AND source_text IN (SELECT text FROM segments WHERE recording_id = ?1
                                     GROUP BY text HAVING COUNT(*) > 1)",
            params![recording_id],
        )?,
    };
    Ok(())
}

/// After a passage was removed (ADR-0095). `lines` are all from before, each with whether it is gone. A
/// translation that was made with a line that is gone can say what that one said, so it goes too. A text that is
/// still repeated was repeated before, so its translation was made alone and stays.
pub(super) fn prune_removed<'a>(
    tx: &rusqlite::Transaction<'_>,
    recording_id: &str,
    lines: impl Iterator<Item = (&'a str, bool)>,
) -> Result<()> {
    prune_gone(tx, recording_id)?;
    let lines: Vec<_> = lines.filter(|(text, _)| !text.trim().is_empty()).collect();
    for (i, (text, _)) in lines.iter().enumerate() {
        let before = &lines[i.saturating_sub(CONTEXT_LINES)..i];
        let alone = lines.iter().filter(|(other, _)| other == text).count() > 1;
        if !alone && before.iter().any(|(_, gone)| *gone) {
            tx.execute(
                "DELETE FROM segment_translations WHERE recording_id = ?1 AND source_text = ?2",
                params![recording_id, text],
            )?;
        }
    }
    Ok(())
}

fn prune_gone(tx: &rusqlite::Transaction<'_>, recording_id: &str) -> Result<()> {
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

/// The last lines of `earlier` that fit into the limits, in transcript order.
fn context(earlier: &[(String, bool)]) -> Vec<String> {
    let mut bytes = 0;
    let mut lines: Vec<String> = earlier
        .iter()
        .rev()
        .take(CONTEXT_LINES)
        .map(|(text, _)| text.clone())
        .take_while(|text| {
            bytes += text.len();
            bytes <= MAX_CONTEXT_BYTES
        })
        .collect();
    lines.reverse();
    lines
}

impl SqliteStore {
    /// The lines without a translation into `target`, in transcript order, each text once. Empty
    /// lines and lines over 4096 bytes are left out.
    pub fn untranslated_lines(
        &self,
        recording_id: &str,
        target: &str,
    ) -> Result<Vec<UntranslatedLine>> {
        check_target(target)?;
        let conn = self.conn();
        let mut statement = conn.prepare(
            "SELECT s.text, EXISTS (SELECT 1 FROM segment_translations t
                                     WHERE t.recording_id = ?1 AND t.target = ?2
                                       AND t.source_text = s.text)
               FROM segments s
              WHERE s.recording_id = ?1
              ORDER BY s.idx",
        )?;
        let lines = statement
            .query_map(params![recording_id, target], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
            })?
            .filter(|line| !matches!(line, Ok((text, _)) if text.trim().is_empty()))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut count = HashMap::new();
        for (text, _) in &lines {
            *count.entry(text.as_str()).or_insert(0) += 1;
        }
        let mut seen = HashSet::new();
        let mut untranslated = Vec::new();
        for (index, (text, translated)) in lines.iter().enumerate() {
            if *translated || text.len() > MAX_SOURCE_BYTES || !seen.insert(text) {
                continue;
            }
            let before = if count[text.as_str()] > 1 {
                Vec::new()
            } else {
                context(&lines[..index])
            };
            untranslated.push(UntranslatedLine {
                text: text.clone(),
                before,
                removals: self.removals.load(Ordering::SeqCst),
            });
        }
        Ok(untranslated)
    }

    /// Saves the translation of `line`. Returns `false` and saves nothing when a correction or a
    /// new transcript arrived during the run and the text is gone, or is there more than once
    /// although it was translated with the lines before it. Neither when a passage was removed meanwhile and
    /// one of those lines is gone: the translation can say what it said (ADR-0095).
    pub fn save_segment_translation(
        &self,
        recording_id: &str,
        target: &str,
        line: &UntranslatedLine,
        translation: &str,
    ) -> Result<bool> {
        check_target(target)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let lines_with = |text: &str| -> rusqlite::Result<i64> {
            tx.query_row(
                "SELECT COUNT(*) FROM segments WHERE recording_id = ?1 AND text = ?2",
                params![recording_id, text],
                |r| r.get(0),
            )
        };
        let count = lines_with(&line.text)?;
        if count == 0 || (count > 1 && !line.before.is_empty()) {
            return Ok(false);
        }
        if line.removals != self.removals.load(Ordering::SeqCst) {
            for before in &line.before {
                if lines_with(before)? == 0 {
                    return Ok(false);
                }
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO segment_translations
               (recording_id, target, source_text, translation)
             VALUES (?1, ?2, ?3, ?4)",
            params![recording_id, target, line.text, translation],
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
    use super::super::tests::edit;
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

    fn line(text: &str, before: &[&str]) -> UntranslatedLine {
        UntranslatedLine {
            text: text.into(),
            before: before.iter().map(|text| text.to_string()).collect(),
            removals: 0,
        }
    }

    fn save(s: &SqliteStore, recording_id: &str, src: &str, tr: &str) -> bool {
        s.save_segment_translation(recording_id, "en", &line(src, &[]), tr)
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

    fn untranslated(s: &SqliteStore, target: &str) -> Vec<String> {
        let lines = s.untranslated_lines("r", target).unwrap();
        lines.into_iter().map(|line| line.text).collect()
    }

    #[test]
    fn untranslated_lines_are_ordered_unique_and_skip_empty_and_long_lines() {
        let long = "あ".repeat(1366); // 4098 bytes
        let s = store(&["はい", "  ", "議題", "はい", &long, "以上"]);
        assert_eq!(untranslated(&s, "en"), vec!["はい", "議題", "以上"]);
        assert!(save(&s, "r", "議題", "Agenda"));
        assert_eq!(untranslated(&s, "en"), vec!["はい", "以上"]);
        assert_eq!(untranslated(&s, "ja").len(), 3);
        assert!(s.untranslated_lines("r", "fr").is_err());
        assert_eq!(
            s.list_segment_translations("r", "en").unwrap(),
            vec![SegmentTranslation {
                source_text: "議題".into(),
                translation: "Agenda".into()
            }]
        );
    }

    #[test]
    fn a_line_comes_with_the_three_lines_before_it() {
        let before = |s: &SqliteStore, text: &str| {
            let lines = s.untranslated_lines("r", "en").unwrap();
            lines.into_iter().find(|l| l.text == text).unwrap().before
        };
        let s = store(&["一", "二", " ", "三", "はい", "四", "はい", "五"]);
        assert!(before(&s, "一").is_empty());
        assert_eq!(before(&s, "三"), vec!["一", "二"]);
        assert_eq!(before(&s, "五"), vec!["はい", "四", "はい"]);
        // A repeated line has one translation, so it gets no context.
        assert!(before(&s, "はい").is_empty());
        // A line that has its translation is still context.
        assert!(save(&s, "r", "四", "Four"));
        assert_eq!(before(&s, "五"), vec!["はい", "四", "はい"]);

        // 340 characters are 1020 bytes: the line before it does not fit any more.
        let long = "長".repeat(340);
        let s = store(&["前置き", &long, "はい", "議題"]);
        assert_eq!(before(&s, "はい"), vec![long.clone()]);
        assert_eq!(before(&s, "議題"), vec!["はい"]);
    }

    #[test]
    fn save_refuses_a_text_the_transcript_no_longer_has() {
        let s = store(&["はい"]);
        assert!(!save(&s, "r", "いいえ", "No"));
        assert!(!save(&s, "x", "はい", "Yes"));
        assert!(s
            .save_segment_translation("r", "de", &line("はい", &[]), "Ja")
            .is_err());
        assert!(sources(&s).is_empty());
    }

    #[test]
    fn a_text_that_becomes_repeated_loses_the_translation_made_with_other_lines() {
        let s = store(&["中止ですか", "はい", "議題", "次", "以上"]);
        let with_context = line("はい", &["中止ですか"]);
        let save_it = |s: &SqliteStore| {
            s.save_segment_translation("r", "en", &with_context, "Yes, it is cancelled")
                .unwrap()
        };
        assert!(save_it(&s) && save(&s, "r", "議題", "Agenda"));
        s.update_segment_text("r", 3, "はい").unwrap();
        assert_eq!(sources(&s), vec!["議題"]);
        assert_eq!(
            s.untranslated_lines("r", "en").unwrap()[1],
            line("はい", &[])
        );

        // A run that had read the lines before the correction does not bring it back.
        assert!(!save_it(&s));
        // Made alone, it stays for a third line with this text.
        assert!(save(&s, "r", "はい", "Yes"));
        s.update_segment_text("r", 4, "はい").unwrap();
        assert_eq!(sources(&s), vec!["はい", "議題"]);

        let s = store(&["中止ですか", "はい", "議題"]);
        assert!(save_it(&s) && save(&s, "r", "議題", "Agenda"));
        s.replace_transcript("r", &transcript(&["はい", "議題", "はい"]), &[])
            .unwrap();
        assert_eq!(sources(&s), vec!["議題"]);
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
    fn correcting_several_lines_drops_translations_of_old_and_newly_repeated_texts() {
        let s = store(&["田仲です", "はい", "田仲さん", "議題", "以上"]);
        for text in ["田仲です", "はい", "議題"] {
            assert!(save(&s, "r", text, "x"));
        }
        // Two more lines say yes at once, so three have the text that one had.
        let edits = [
            edit(0, "田仲です", "田中です"),
            edit(2, "田仲さん", "はい"),
            edit(4, "以上", "はい"),
        ];
        assert_eq!(s.update_segment_texts("r", &edits).unwrap(), 3);
        assert_eq!(sources(&s), vec!["議題"]);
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
