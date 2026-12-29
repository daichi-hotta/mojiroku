//! Take a passage out of a recording (ADR-0095): its lines and everything else that says what was said then.
//! The audio is silenced by the caller, and no time changes.
use super::*;
use std::ops::Range;

/// Has its row while words that were deleted can still be in the file.
pub(super) const DDL: &str =
    "CREATE TABLE IF NOT EXISTS tidy_up_owed (id INTEGER PRIMARY KEY CHECK (id = 1))";

pub(super) fn owe_tidy_up(tx: &Connection) -> Result<()> {
    tx.execute("INSERT OR IGNORE INTO tidy_up_owed VALUES (1)", [])?;
    Ok(())
}

/// Deleted words are also in the parts of the search index, in the log of SQLite, and in space that an older
/// version freed without overwriting it. An error is none for the caller, because the next start tries again.
pub(super) fn tidy_up_if_owed(conn: &Connection) {
    let owed = "SELECT EXISTS (SELECT 1 FROM tidy_up_owed)";
    if !matches!(conn.query_row(owed, [], |r| r.get(0)), Ok(true)) {
        return;
    }
    let _ = conn.execute_batch(
        "INSERT INTO rec_fts(rec_fts) VALUES('optimize'); VACUUM; DELETE FROM tidy_up_owed;",
    );
    let _ = super::empty_log(conn);
}

impl SqliteStore {
    /// Delete the lines that touch `ms`, after `silence` has silenced the audio. `lines` is how many the user
    /// agreed to; with any other number nothing happens. The connection is held meanwhile, so no job reads
    /// audio or lines that are about to go, and `silence` must not use the store. If something fails after
    /// `silence`, the lines are still there and the same call finishes the work.
    ///
    /// The minutes, the title and the note stay, because only the user can tell what in them is about the
    /// passage. The minutes are marked out of date. Older versions of them, which no screen shows, go, and
    /// those that stay go as soon as there is a new version.
    pub fn remove_passage(
        &self,
        recording_id: &str,
        ms: Range<u64>,
        lines: usize,
        silence: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        super::recording::refuse_while_busy(&tx, recording_id)?;
        let (start, end) = (ms.start as i64, ms.end as i64);
        let all: Vec<(u32, Option<String>, bool, String)> = tx
            .prepare(
                // A line without a length counts as a moment.
                "SELECT idx, speaker_id, start_ms < ?3 AND MAX(end_ms, start_ms + 1) > ?2, text
                   FROM segments WHERE recording_id = ?1 ORDER BY idx",
            )?
            .query_map(params![recording_id, start, end], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let gone = all.iter().filter(|(_, _, gone, _)| *gone).count();
        if gone == 0 || gone != lines {
            return Err(CoreError::Db("error.segment.changed".into()));
        }
        silence()?;

        // Also those whose lines the user gave to somebody else: their voiceprint comes from this sound.
        let mut spoke: std::collections::BTreeSet<String> = tx
            .prepare(
                "SELECT c.predicted FROM speaker_corrections c
                   JOIN segments s ON s.recording_id = c.recording_id AND s.idx = c.idx
                  WHERE c.recording_id = ?1 AND c.predicted IS NOT NULL
                    AND s.start_ms < ?3 AND MAX(s.end_ms, s.start_ms + 1) > ?2",
            )?
            .query_map(params![recording_id, start, end], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let gone = all.iter().filter(|(_, _, gone, _)| *gone);
        spoke.extend(gone.filter_map(|(_, speaker, _, _)| speaker.clone()));

        let mut next = 0;
        for (idx, _, gone, _) in &all {
            if *gone {
                for table in ["segments", "speaker_corrections"] {
                    tx.execute(
                        &format!("DELETE FROM {table} WHERE recording_id = ?1 AND idx = ?2"),
                        params![recording_id, idx],
                    )?;
                }
                continue;
            }
            // The number of a line is its place. It only gets smaller, so it is free already.
            if *idx != next {
                for table in ["segments", "speaker_corrections"] {
                    tx.execute(
                        &format!(
                            "UPDATE {table} SET idx = ?3 WHERE recording_id = ?1 AND idx = ?2"
                        ),
                        params![recording_id, idx, next],
                    )?;
                }
            }
            next += 1;
        }
        let lines = all.iter().map(|(_, _, gone, text)| (text.as_str(), *gone));
        super::segment_translation::prune_removed(&tx, recording_id, lines)?;

        // A new transcript takes words from the captions (ADR-0077). Old ones do not say when they were
        // spoken, so all of them go.
        tx.execute(
            "DELETE FROM live_captions WHERE recording_id = ?1
               AND (start_ms IS NULL OR end_ms IS NULL
                    OR (start_ms < ?3 AND MAX(end_ms, start_ms + 1) > ?2))",
            params![recording_id, start, end],
        )?;
        tx.execute(
            "DELETE FROM live_translations WHERE recording_id = ?1 AND NOT EXISTS
               (SELECT 1 FROM live_captions c
                 WHERE c.recording_id = ?1 AND c.caption_id = live_translations.source_id)",
            params![recording_id],
        )?;

        // Somebody can be heard without getting a line, because another voice was there longer. Nothing says when
        // that was, so it counts as during the passage, also when the user gave them a line since.
        let without_a_line: Vec<String> = tx
            .prepare(
                "SELECT speaker_id FROM speaker_embeddings e WHERE recording_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM segments s
                                    WHERE s.recording_id = ?1 AND s.speaker_id = e.speaker_id
                                      AND NOT EXISTS (SELECT 1 FROM speaker_corrections c
                                                       WHERE c.recording_id = ?1 AND c.idx = s.idx
                                                         AND c.predicted IS NOT e.speaker_id))
                   AND NOT EXISTS (SELECT 1 FROM speaker_corrections
                                    WHERE recording_id = ?1 AND predicted = e.speaker_id)",
            )?
            .query_map(params![recording_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        spoke.extend(without_a_line);
        spoke.remove(crate::merge::SELF_SPEAKER_ID);

        // Somebody who spoke only then was not in what is left.
        let mut somebody_left = false;
        for speaker in spoke {
            // A line that only the user gave to them says nothing about where the voiceprint is from.
            let heard: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM segments s WHERE s.recording_id = ?1 AND s.speaker_id = ?2
                   AND NOT EXISTS (SELECT 1 FROM speaker_corrections c
                                    WHERE c.recording_id = ?1 AND c.idx = s.idx
                                      AND c.predicted IS NOT ?2))",
                params![recording_id, speaker],
                |r| r.get(0),
            )?;
            if heard {
                continue;
            }
            let forget = |table: &str| {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE recording_id = ?1 AND speaker_id = ?2"),
                    params![recording_id, speaker],
                )
            };
            forget("speaker_embeddings")?;
            forget("speaker_matches")?;
            // A line that the user gave to somebody else can still be given back.
            let named: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM segments WHERE recording_id = ?1 AND speaker_id = ?2)
                     OR EXISTS (SELECT 1 FROM speaker_corrections WHERE recording_id = ?1 AND predicted = ?2)",
                params![recording_id, speaker],
                |r| r.get(0),
            )?;
            if !named {
                forget("speakers")?;
                somebody_left = true;
            }
        }
        if somebody_left {
            // The number can go to somebody else now, so it no longer tells who is meant in the minutes.
            tx.execute(
                "UPDATE summaries SET stale = 1 WHERE recording_id = ?1",
                params![recording_id],
            )?;
        } else {
            tx.execute(super::recording::MARK_EDITED, params![recording_id])?;
        }
        tx.execute(
            "DELETE FROM summaries WHERE recording_id = ?1 AND EXISTS
               (SELECT 1 FROM summaries n
                 WHERE n.recording_id = ?1 AND n.template_id = summaries.template_id
                   AND (n.created_at, n.id) > (summaries.created_at, summaries.id))",
            params![recording_id],
        )?;
        tx.execute(
            "UPDATE summaries SET before_removal = 1 WHERE recording_id = ?1",
            params![recording_id],
        )?;
        super::recording::index_lines(&tx, recording_id)?;
        owe_tidy_up(&tx)?;
        tx.commit()?;
        *self
            .removals_by_recording()
            .entry(recording_id.into())
            .or_default() += 1;
        tidy_up_if_owed(&conn);
        Ok(())
    }

    fn removals_by_recording(&self) -> MutexGuard<'_, HashMap<String, u64>> {
        self.removals.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many passages were removed since the start.
    pub(crate) fn removals(&self) -> u64 {
        self.removals_by_recording().values().sum()
    }

    /// The same for one recording.
    pub(crate) fn removals_from(&self, recording_id: &str) -> u64 {
        let all = self.removals_by_recording();
        all.get(recording_id).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of four seconds: Kim, the user, Lee, Kim, the user.
    fn store() -> SqliteStore {
        store_in(SqliteStore::open_in_memory().unwrap())
    }

    fn store_in(s: SqliteStore) -> SqliteStore {
        let rec = Recording {
            id: "r".into(),
            source_type: SourceType::Live,
            title: None,
            duration_ms: 20_000,
            sample_rate: 48_000,
            created_at: "2026-12-29T00:00:00Z".into(),
        };
        let lines = [
            ("S1", "予算の話"),
            ("self", "わかりました"),
            ("S2", "家族の病気の話"),
            ("S1", "お大事に"),
            ("self", "採用の話"),
        ];
        let segments = (0..).zip(lines).map(|(i, (speaker, text))| Segment {
            idx: i,
            start_ms: u64::from(i) * 4_000,
            end_ms: u64::from(i) * 4_000 + 4_000,
            text: text.into(),
            speaker_id: Some(speaker.into()),
        });
        let transcript = Transcript {
            language: Some("ja".into()),
            segments: segments.collect(),
        };
        let speakers = ["self", "S1", "S2"].map(|id| Speaker {
            id: id.into(),
            label: id.into(),
            display_name: None,
        });
        s.save_recording(&rec, &transcript, &speakers).unwrap();
        let minutes = Summary {
            template_id: "minutes".into(),
            content: "議事録".into(),
            action_items: vec![],
            stale: false,
        };
        s.save_summary("r", &minutes).unwrap();
        s.conn()
            .execute_batch(
                "INSERT INTO speaker_embeddings VALUES ('r', 'S1', x'0000803f', 'm', 9), ('r', 'S2', x'0000803f', 'm', 9);
                 INSERT INTO speaker_corrections (recording_id, idx, corrected) VALUES ('r', 0, 'S1'), ('r', 2, 'S2'), ('r', 4, 'self');
                 INSERT INTO segment_translations VALUES ('r', 'en', '家族の病気の話', 'x'), ('r', 'en', '採用の話', 'y');
                 INSERT INTO live_captions (recording_id, caption_id, text, committed, track, start_ms, end_ms)
                   VALUES ('r', 0, 'a', 1, 'mic', 0, 8000), ('r', 2, 'b', 1, 'mic', 7000, 9000), ('r', 4, 'c', 1, 'mic', 16000, 17000);
                 INSERT INTO live_translations VALUES ('r', 0, 0, 'a', 'en', 'a'), ('r', 1, 2, 'b', 'en', 'b');",
            )
            .unwrap();
        s
    }

    fn column<T: rusqlite::types::FromSql>(s: &SqliteStore, sql: &str) -> Vec<T> {
        let conn = s.conn();
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        rows.collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn nothing_that_was_said_then_is_left() {
        let s = store();
        s.conn()
            .execute_batch(
                "UPDATE speaker_corrections SET idx = 1, corrected = 'self' WHERE idx = 0",
            )
            .unwrap();
        s.remove_passage("r", 8_000..16_000, 2, || Ok(())).unwrap();
        let detail = s.get_recording_detail("r").unwrap().unwrap();
        let lines: Vec<_> = detail.transcript.segments.iter().collect();
        assert_eq!(
            lines
                .iter()
                .map(|l| (l.idx, l.start_ms, l.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (0, 0, "予算の話"),
                (1, 4_000, "わかりました"),
                (2, 16_000, "採用の話")
            ]
        );
        // Only S2 spoke nowhere else.
        let ids: Vec<_> = detail.speakers.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["S1", "self"]);
        assert_eq!(
            column::<String>(&s, "SELECT speaker_id FROM speaker_embeddings"),
            ["S1"]
        );
        assert_eq!(
            column::<u32>(&s, "SELECT idx FROM speaker_corrections ORDER BY idx"),
            [1, 2]
        );
        // The line after the passage was translated together with it.
        assert!(column::<String>(&s, "SELECT source_text FROM segment_translations").is_empty());
        // The caption that begins before the passage goes too, the one that ends with its start stays.
        assert_eq!(
            column::<u32>(&s, "SELECT caption_id FROM live_captions"),
            [0, 4]
        );
        assert_eq!(
            column::<u32>(&s, "SELECT source_id FROM live_translations"),
            [0]
        );
        assert!(s.search_recordings("家族の病気").unwrap().is_empty());
        assert_eq!(s.search_recordings("採用の話").unwrap().len(), 1);
        assert_eq!(column::<u32>(&s, "SELECT stale FROM summaries"), [1]);
        assert_eq!(detail.recording.duration_ms, 20_000);
    }

    #[test]
    fn the_words_are_not_left_in_the_files_of_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let s = SqliteStore::open(&dir.path().join("a.db")).unwrap();
        let word = "zebrafinch";
        let segment = |idx: u32, text: String| Segment {
            idx,
            start_ms: u64::from(idx) * 1_000,
            end_ms: u64::from(idx) * 1_000 + 1_000,
            text,
            speaker_id: None,
        };
        let mut lines: Vec<_> = (0..200)
            .map(|i| segment(i, format!("line {i} of the talk")))
            .collect();
        lines[100].text = format!("the {word} is here");
        let rec = Recording {
            id: "r".into(),
            source_type: SourceType::File,
            title: None,
            duration_ms: 200_000,
            sample_rate: 16_000,
            created_at: "2026-12-29T00:00:00Z".into(),
        };
        let transcript = Transcript {
            language: None,
            segments: lines,
        };
        // Older versions left deleted words in the file.
        s.conn()
            .pragma_update(None, "secure_delete", "OFF")
            .unwrap();
        s.save_recording(&rec, &transcript, &[]).unwrap();
        s.conn()
            .execute_batch(
                "CREATE TABLE old AS SELECT text FROM segments, (SELECT 1 UNION SELECT 2); DROP TABLE old;",
            )
            .unwrap();
        s.conn().pragma_update(None, "secure_delete", "ON").unwrap();
        let count = || -> usize {
            let files = std::fs::read_dir(dir.path()).unwrap();
            files
                .map(|f| std::fs::read(f.unwrap().path()).unwrap())
                .map(|bytes| {
                    let words = bytes.windows(word.len());
                    words.filter(|w| *w == word.as_bytes()).count()
                })
                .sum()
        };
        assert!(count() > 0);
        // Another program reads, so the log has to wait for the next start.
        let path = dir.path().join("a.db");
        let reader = rusqlite::Connection::open(&path).unwrap();
        reader
            .execute_batch("BEGIN; SELECT COUNT(*) FROM segments;")
            .unwrap();
        s.remove_passage("r", 100_000..101_000, 1, || Ok(()))
            .unwrap();
        assert!(count() > 0);
        reader.execute_batch("COMMIT").unwrap();
        drop(SqliteStore::open(&path).unwrap());
        assert_eq!(count(), 0);
    }

    #[test]
    fn without_another_reader_the_words_are_gone_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        let s = store_in(SqliteStore::open(&path).unwrap());
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        let word = "家族の病気".as_bytes();
        for file in std::fs::read_dir(dir.path()).unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            assert!(!bytes.windows(word.len()).any(|w| w == word));
        }
    }

    #[test]
    fn a_speaker_whom_another_line_can_go_back_to_stays_without_a_voiceprint() {
        let s = store();
        s.conn()
            .execute_batch(
                "UPDATE segments SET speaker_id = 'S1' WHERE idx = 2;
                 UPDATE speaker_corrections SET predicted = 'S2', corrected = 'S1' WHERE idx IN (0, 2);",
            )
            .unwrap();
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        assert_eq!(
            column::<String>(&s, "SELECT speaker_id FROM speaker_embeddings"),
            ["S1"]
        );
        assert_eq!(
            column::<String>(&s, "SELECT speaker_id FROM speakers ORDER BY speaker_id"),
            ["S1", "S2", "self"]
        );
    }

    #[test]
    fn a_voiceprint_goes_when_only_a_line_given_by_hand_is_left() {
        let s = store();
        s.conn()
            .execute_batch(
                "UPDATE segments SET speaker_id = 'S2' WHERE idx = 0;
                 UPDATE speaker_corrections SET predicted = 'S1', corrected = 'S2' WHERE idx = 0;",
            )
            .unwrap();
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        assert_eq!(
            column::<String>(&s, "SELECT speaker_id FROM speaker_embeddings"),
            ["S1"]
        );
        assert_eq!(
            column::<String>(&s, "SELECT speaker_id FROM speakers ORDER BY speaker_id"),
            ["S1", "S2", "self"]
        );
    }

    #[test]
    fn a_voiceprint_stays_with_a_line_that_was_heard_as_that_person_and_corrected_to_them() {
        let s = store();
        // Line 0 was given to S2, and a new detection hears S2 there too.
        s.conn()
            .execute_batch(
                "UPDATE segments SET speaker_id = 'S2' WHERE idx = 0;
                 DELETE FROM speaker_corrections;
                 INSERT INTO speaker_corrections (recording_id, idx, predicted, corrected) VALUES ('r', 0, 'S2', 'S2');",
            )
            .unwrap();
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        let left = "SELECT speaker_id FROM speaker_embeddings ORDER BY speaker_id";
        assert!(column::<String>(&s, left).contains(&"S2".to_string()));
    }

    #[test]
    fn a_voice_that_got_no_line_goes_too() {
        let s = store();
        s.conn()
            .execute_batch(
                "INSERT INTO speakers (recording_id, speaker_id, label) VALUES ('r', 'S9', 'S9');
                 INSERT INTO speaker_embeddings VALUES ('r', 'S9', x'0000803f', 'm', 9);",
            )
            .unwrap();
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        for table in ["speakers", "speaker_embeddings"] {
            let left = column::<String>(&s, &format!("SELECT speaker_id FROM {table}"));
            assert!(!left.contains(&"S9".to_string()), "{table}: {left:?}");
        }
    }

    #[test]
    fn a_voice_that_got_a_line_only_by_hand_loses_its_voiceprint() {
        let s = store();
        s.conn()
            .execute_batch(
                "INSERT INTO speakers (recording_id, speaker_id, label) VALUES ('r', 'S9', 'S9');
                 INSERT INTO speaker_embeddings VALUES ('r', 'S9', x'0000803f', 'm', 9);
                 DELETE FROM speaker_corrections;
                 INSERT INTO speaker_corrections (recording_id, idx, predicted, corrected)
                   SELECT 'r', 0, speaker_id, 'S9' FROM segments WHERE recording_id = 'r' AND idx = 0;
                 UPDATE segments SET speaker_id = 'S9' WHERE recording_id = 'r' AND idx = 0;",
            )
            .unwrap();
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        let has = |table: &str| {
            column::<String>(&s, &format!("SELECT speaker_id FROM {table}"))
                .contains(&"S9".to_string())
        };
        assert!(!has("speaker_embeddings"));
        // The line is still theirs.
        assert!(has("speakers"));
    }

    #[test]
    fn minutes_from_before_go_with_the_next_version() {
        let s = store();
        let minutes = |content: &str| Summary {
            template_id: "minutes".into(),
            content: content.into(),
            action_items: vec![],
            stale: false,
        };
        let kept =
            |s: &SqliteStore| column::<String>(s, "SELECT content FROM summaries ORDER BY id");
        s.save_summary("r", &minutes("病気の話")).unwrap();
        assert_eq!(kept(&s), ["議事録", "病気の話"]);
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        assert_eq!(kept(&s), ["病気の話"]);
        // A correction by hand can leave words, so it counts as made before, too.
        let (id, _) = s.edit_summary("r", "minutes", "病気の話", "話").unwrap();
        assert_eq!(kept(&s), ["話"]);
        assert!(!s.has_earlier_summary(id).unwrap());
        s.save_summary("r", &minutes("新しい")).unwrap();
        assert_eq!(kept(&s), ["新しい"]);
        let id = s.save_summary("r", &minutes("もう一度")).unwrap();
        assert_eq!(kept(&s), ["新しい", "もう一度"]);
        assert!(s.has_earlier_summary(id).unwrap());
        assert!(column::<i64>(&s, "SELECT id FROM tidy_up_owed").is_empty());
    }

    #[test]
    fn translations_that_know_the_passage_go_and_repeated_lines_keep_theirs() {
        let s = store();
        s.conn()
            .execute_batch(
                "UPDATE segments SET text = 'はい' WHERE idx IN (1, 4);
                 INSERT INTO segments (recording_id, idx, start_ms, end_ms, text) VALUES
                   ('r', 5, 20000, 21000, 'あ'), ('r', 6, 21000, 22000, 'い'), ('r', 7, 22000, 23000, 'う');
                 DELETE FROM segment_translations;
                 INSERT INTO segment_translations SELECT DISTINCT 'r', 'en', text, 'x' FROM segments;",
            )
            .unwrap();
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        assert_eq!(
            column::<String>(
                &s,
                "SELECT source_text FROM segment_translations ORDER BY source_text"
            ),
            ["い", "う", "はい", "予算の話"]
        );
        // An answer that was made with a line that is gone.
        let line = |before: &str| UntranslatedLine {
            text: "お大事に".into(),
            before: vec![before.into()],
            removals: 0,
        };
        let save = |line| s.save_segment_translation("r", "en", &line, "x");
        assert!(!save(line("家族の病気の話")).unwrap());
        assert!(save(line("はい")).unwrap());
        // Without a removal since, the line before was only corrected.
        let corrected = UntranslatedLine {
            removals: 1,
            ..line("家族の病気の話")
        };
        assert!(save(corrected).unwrap());
        // One in another recording does not count.
        assert_eq!(
            (s.removals(), s.removals_from("r"), s.removals_from("other")),
            (1, 1, 0)
        );
    }

    #[test]
    fn a_title_made_from_the_lines_before_is_not_saved() {
        let s = store();
        assert!(s.save_made_title("r", "予算", None, 5).unwrap());
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        assert!(!s.save_made_title("r", "病気", Some("予算"), 5).unwrap());
        assert!(!s.save_made_title("r", "病気", None, 4).unwrap());
        let title = |s: &SqliteStore| {
            s.get_recording_detail("r")
                .unwrap()
                .unwrap()
                .recording
                .title
        };
        assert_eq!(title(&s).as_deref(), Some("予算"));
        assert!(s.save_made_title("r", "採用", Some("予算"), 4).unwrap());
        assert_eq!(title(&s).as_deref(), Some("採用"));
    }

    #[test]
    fn a_voiceprint_goes_also_when_its_lines_were_given_to_somebody_else() {
        let s = store();
        s.conn()
            .execute_batch(
                "UPDATE segments SET speaker_id = 'S1' WHERE idx = 2;
                 UPDATE speaker_corrections SET predicted = 'S2', corrected = 'S1' WHERE idx = 2;",
            )
            .unwrap();
        s.remove_passage("r", 8_000..12_000, 1, || Ok(())).unwrap();
        assert_eq!(
            column::<String>(&s, "SELECT speaker_id FROM speaker_embeddings"),
            ["S1"]
        );
        assert_eq!(
            column::<String>(&s, "SELECT speaker_id FROM speakers ORDER BY speaker_id"),
            ["S1", "self"]
        );
    }

    #[test]
    fn a_line_that_reaches_into_the_passage_counts() {
        let s = store();
        let wrong = s.remove_passage("r", 9_000..12_001, 1, || panic!("not silenced"));
        assert!(wrong
            .unwrap_err()
            .to_string()
            .contains("error.segment.changed"));
        s.remove_passage("r", 9_000..12_001, 2, || Ok(())).unwrap();
        // The speakers are the same people as before when nobody is gone.
        let s = store();
        s.remove_passage("r", 12_000..16_000, 1, || Ok(())).unwrap();
        assert_eq!(column::<u32>(&s, "SELECT stale FROM summaries"), [2]);
    }

    #[test]
    fn captions_without_times_all_go() {
        let s = store();
        s.conn()
            .execute_batch("UPDATE live_captions SET track = NULL, start_ms = NULL, end_ms = NULL")
            .unwrap();
        s.remove_passage("r", 0..4_000, 1, || Ok(())).unwrap();
        assert!(column::<u32>(&s, "SELECT caption_id FROM live_captions").is_empty());
        assert!(column::<u32>(&s, "SELECT source_id FROM live_translations").is_empty());
    }

    #[test]
    fn the_lines_stay_when_the_audio_cannot_be_silenced_or_a_job_runs() {
        let s = store();
        let failed = s.remove_passage("r", 0..4_000, 1, || Err(CoreError::Cancelled));
        assert!(matches!(failed, Err(CoreError::Cancelled)));
        s.conn()
            .execute_batch("INSERT INTO jobs (id, recording_id, kind, status, params) VALUES ('j', 'r', 'transcribe', 'pending', '{}')")
            .unwrap();
        let busy = s.remove_passage("r", 0..4_000, 1, || panic!("not silenced"));
        assert!(busy.unwrap_err().to_string().contains("error.segment.busy"));
        assert_eq!(column::<u32>(&s, "SELECT idx FROM segments").len(), 5);
    }
}
