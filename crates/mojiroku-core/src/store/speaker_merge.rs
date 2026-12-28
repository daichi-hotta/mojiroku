//! Join two speakers of a recording who are the same person (Issue #602).
use super::recording::{refuse_while_busy, MARK_EDITED};
use super::speaker::{read_speakers, set_name};
use super::*;
use crate::merge::SELF_SPEAKER_ID;
use crate::room::is_room_label;
use crate::summarize::names::has_label;

impl SqliteStore {
    /// Give everything of the speaker `from` to `into` and remove `from`, in one transaction. Refused
    /// when one is missing, both are the same, one is `self`, or only one is in the room: a new
    /// detection takes the track of a line from its speaker (ADR-0085). Also while a job runs.
    pub fn merge_speakers(&self, recording_id: &str, from: &str, into: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        refuse_while_busy(&tx, recording_id)?;
        let mut speakers = read_speakers(&tx, recording_id)?;
        speakers.retain(|s| s.id != SELF_SPEAKER_ID);
        let find = |id: &str| speakers.iter().find(|s| s.id == id);
        let pair = find(from).zip(find(into)).filter(|(gone, stays)| {
            from != into && is_room_label(&gone.label) == is_room_label(&stays.label)
        });
        let refused = || CoreError::Db("error.speaker.cannot_merge".into());
        let (gone, stays) = pair.ok_or_else(refused)?;

        // While both are there, so that an owner such as 「話者2と3」 becomes one name.
        let name = [stays, gone].iter().find_map(|s| s.display_name.as_deref());
        for id in [into, from] {
            set_name(&tx, recording_id, id, name)?;
        }
        // Only a speaker made by hand goes away with its last line, so a detected one counts for both.
        tx.execute(
            "UPDATE speakers SET manual = (SELECT MIN(manual) FROM speakers WHERE recording_id = ?1
                AND speaker_id IN (?2, ?3)) WHERE recording_id = ?1 AND speaker_id = ?3",
            params![recording_id, from, into],
        )?;
        // A linked voice counts as that person in other recordings, so the link needs the same name.
        let sql = "SELECT name FROM speaker_library WHERE id = (SELECT library_id
            FROM speaker_matches WHERE recording_id = ?1 AND speaker_id = ?2)";
        let person = |id: &str| {
            let found = tx.query_row(sql, params![recording_id, id], |r| r.get::<_, String>(0));
            found.optional()
        };
        let key = name.map(person_key);
        let fits = |n: &Option<String>| n.is_some() && key == n.as_deref().map(person_key);
        let link_moves = fits(&gone.display_name) || fits(&person(from)?);
        // A link that `into` had without a name must not get the voice of somebody else either.
        if stays.display_name.is_none() && gone.display_name.is_some() && !fits(&person(into)?) {
            tx.execute(
                "DELETE FROM speaker_matches WHERE recording_id = ?1 AND speaker_id = ?2",
                params![recording_id, into],
            )?;
        }
        let voices: Vec<(Vec<f32>, String, i64)> = tx
            .prepare(
                "SELECT vector, model, duration_ms FROM speaker_embeddings WHERE recording_id = ?1
                    AND speaker_id IN (?2, ?3) ORDER BY duration_ms DESC, speaker_id = ?2",
            )?
            .query_map(params![recording_id, from, into], |r| {
                Ok((blob_to_f32(&r.get::<_, Vec<u8>>(0)?), r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        if let [(long, model, long_ms), (short, other, short_ms)] = &voices[..] {
            // Vectors of different models cannot be compared, so the longer one stays.
            let (mut vector, mut ms) = (long.clone(), *long_ms);
            if model == other && long.len() == short.len() {
                let by = |ms: i64, v: &[f32]| v.iter().map(|x| x * ms.max(1) as f32).collect();
                vector = l2_mean(&[by(*long_ms, long), by(*short_ms, short)]);
                ms += short_ms;
            }
            tx.execute(
                "UPDATE speaker_embeddings SET vector = ?3, model = ?4, duration_ms = ?5
                  WHERE recording_id = ?1 AND speaker_id = ?2",
                params![recording_id, into, f32_to_blob(&vector), model, ms],
            )?;
        }
        // Corrections that name one speaker twice now stay: they protect the line (ADR-0060).
        // OR IGNORE: a voiceprint or link that `into` has stays, and the one of `from` is deleted below.
        for (table, column) in [
            ("segments", "speaker_id"),
            ("speaker_embeddings", "speaker_id"),
            ("speaker_matches", "speaker_id"),
            ("speaker_corrections", "predicted"),
            ("speaker_corrections", "corrected"),
        ] {
            if table == "speaker_matches" && !link_moves {
                continue;
            }
            let sql = format!(
                "UPDATE OR IGNORE {table} SET {column} = ?3 WHERE recording_id = ?1 AND {column} = ?2"
            );
            tx.execute(&sql, params![recording_id, from, into])?;
        }
        for table in ["speaker_embeddings", "speaker_matches", "speakers"] {
            let sql = format!("DELETE FROM {table} WHERE recording_id = ?1 AND speaker_id = ?2");
            tx.execute(&sql, params![recording_id, from])?;
        }
        tx.execute(MARK_EDITED, params![recording_id])?;
        // The next speaker made by hand can get the number of `from`. Minutes that still have it, as in
        // 「話者1〜3」 or when neither has a name, must not take that person's name.
        let minutes: Vec<(i64, String)> = tx
            .prepare("SELECT id, content FROM summaries WHERE recording_id = ?1")?
            .query_map(params![recording_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, _) in minutes.iter().filter(|(_, text)| has_label(text, gone)) {
            tx.execute("UPDATE summaries SET stale = 1 WHERE id = ?1", params![id])?;
        }
        Ok(tx.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{rec, transcript};
    use super::*;

    /// One line each of S1, S2 (田中) and S3, and minutes with this text.
    fn store(minutes: &str) -> SqliteStore {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        let sql = format!(
            "UPDATE segments SET speaker_id = 'S' || (idx + 1);
             INSERT INTO speakers (recording_id, speaker_id, label, display_name) VALUES
               ('r1', 'S1', '相手1', NULL), ('r1', 'S2', '相手2', '田中'), ('r1', 'S3', '相手3', NULL),
               ('r1', 'S4', '同席者4', NULL), ('r1', 'self', 'あなた', NULL);
             INSERT INTO speaker_library (id, name) VALUES ('P1', '鈴木'), ('P2', '田中');
             INSERT INTO summaries (recording_id, template_id, content)
               VALUES ('r1', 'minutes', '{minutes}');"
        );
        run(&s, &sql);
        s
    }

    fn run(s: &SqliteStore, sql: &str) {
        s.conn().execute_batch(sql).unwrap();
    }

    /// The value of every row of a table, in the order of its key.
    fn list(s: &SqliteStore, value: &str, table: &str) -> String {
        let rows = format!("(SELECT * FROM {table} ORDER BY 1, 2)");
        let sql = format!("SELECT COALESCE(group_concat({value}, ' '), '') FROM {rows}");
        s.conn().query_row(&sql, [], |r| r.get(0)).unwrap()
    }

    /// The same after `sql` and a join of S2 into S1.
    fn joined(sql: &str, value: &str, table: &str) -> String {
        let s = store("");
        run(&s, sql);
        s.merge_speakers("r1", "S2", "S1").unwrap();
        list(&s, value, table)
    }

    #[test]
    fn lines_and_a_missing_name_move_and_the_others_stay() {
        let s = store("");
        s.rename_speaker("r1", "S3", Some("鈴木")).unwrap();
        for (from, lines) in [("S2", "S1 S1 S3"), ("S3", "S1 S1 S1")] {
            s.merge_speakers("r1", from, "S1").unwrap();
            assert_eq!(list(&s, "speaker_id", "segments"), lines);
        }
        let names = "speaker_id || label || COALESCE(display_name, '')";
        let left = "S1相手1田中 S4同席者4 selfあなた";
        assert_eq!(list(&s, names, "speakers"), left);
        assert_eq!(list(&s, "idx", "speaker_corrections"), "");
    }

    #[test]
    fn minutes_call_both_by_the_name_and_keep_the_labels_without_one() {
        for (from, into, minutes, want) in [
            ("S2", "S1", "話者1が送る", "田中が送る2"),
            ("S3", "S2", "話者3が送る", "田中が送る2"),
            ("S2", "S1", "話者1〜2が送る", "話者1〜2が送る1"),
            ("S3", "S1", "話者1と話者3チーム", "話者1と話者3チーム1"),
            ("S3", "S1", "話者1が送る", "話者1が送る2"),
        ] {
            let s = store(minutes);
            s.merge_speakers("r1", from, into).unwrap();
            assert_eq!(list(&s, "content || stale", "summaries"), want);
        }
    }

    #[test]
    fn only_two_speakers_made_by_hand_become_one_made_by_hand() {
        for (by_hand, want) in [("'S1'", "0"), ("'S2'", "0"), ("'S1', 'S2'", "1")] {
            let sql = format!("UPDATE speakers SET manual = speaker_id IN ({by_hand})");
            assert_eq!(joined(&sql, "manual", "speakers"), format!("{want} 0 0 0"));
        }
    }

    #[test]
    fn the_voiceprint_is_the_average_by_duration() {
        for (from, into, expected, vector) in [
            (Some(("m", 4000)), Some(("m", 3000)), "S1m7000", [0.6, 0.8]),
            (Some(("m", 4000)), None, "S1m4000", [0., 1.]),
            (None, Some(("m", 3000)), "S1m3000", [1., 0.]),
            (Some(("x", 4000)), Some(("m", 3000)), "S1x4000", [0., 1.]),
            (Some(("x", 2000)), Some(("m", 3000)), "S1m3000", [1., 0.]),
        ] {
            let s = store("");
            for (id, vector, voice) in [("S2", [0., 1.], from), ("S1", [1., 0.], into)] {
                let Some((model, ms)) = voice else { continue };
                let voice = crate::diarization::SpeakerEmbedding {
                    speaker_id: id.into(),
                    vector: vector.to_vec(),
                    duration_ms: ms,
                };
                s.save_speaker_embeddings("r1", &[voice], model).unwrap();
            }
            s.merge_speakers("r1", "S2", "S1").unwrap();
            let value = "speaker_id || model || duration_ms";
            assert_eq!(list(&s, value, "speaker_embeddings"), expected);
            let saved = &s.get_speaker_embeddings("r1").unwrap()[0].vector;
            assert!(saved.iter().zip(vector).all(|(a, b)| (a - b).abs() < 1e-5));
        }
    }

    #[test]
    fn a_link_moves_only_with_the_name() {
        let link = "INSERT INTO speaker_matches (recording_id, speaker_id, library_id, confidence)
                    VALUES ('r1', 'S2', 'P2', 1)";
        let links = |sql: &str| joined(sql, "speaker_id || library_id", "speaker_matches");
        for (into, from, person, want) in [
            ("NULL", "'田中'", "田中太郎", "S1P2"),
            ("'田 中'", "'田中'", "田中太郎", "S1P2"),
            ("'田 中'", "'部長'", "田中", "S1P2"),
            ("'鈴木'", "'田中'", "田中", ""),
            ("NULL", "NULL", "田中", ""),
        ] {
            let sql = "UPDATE speakers SET display_name = IIF(speaker_id = 'S1'";
            let sql = format!("{link}; {sql}, {into}, {from}); UPDATE speaker_library SET name = '{person}' WHERE id = 'P2'");
            assert_eq!(links(&sql), want);
        }
        // S1 is linked to 鈴木 and has no name: it becomes 田中, so that link goes.
        let both = format!("{link}, ('r1', 'S1', 'P1', 1)");
        assert_eq!(links(&both), "S1P2");
        let name = |n: &str| {
            format!("{both}; UPDATE speakers SET display_name = '{n}' WHERE speaker_id = 'S1'")
        };
        assert_eq!(links(&name("鈴木")), "S1P1");
        assert_eq!(links(&name("田中")), "S1P1");
        // The same person in the library, only without the name here.
        let same = format!("{both}; UPDATE speaker_library SET name = '田 中' WHERE id = 'P1'");
        assert_eq!(links(&same), "S1P1");
    }

    #[test]
    fn corrections_follow_and_none_goes() {
        let sql = "INSERT INTO speaker_corrections (recording_id, idx, predicted, corrected) VALUES
             ('r1', 0, 'S2', 'S1'), ('r1', 1, 'S1', 'S2'), ('r1', 2, 'S2', 'S3'),
             ('r1', 3, NULL, 'S2'), ('r1', 4, 'S2', NULL), ('r1', 5, 'S2', 'S2')";
        let value = "idx || COALESCE(predicted, '-') || COALESCE(corrected, '-')";
        let rows = joined(sql, value, "speaker_corrections");
        assert_eq!(rows, "0S1S1 1S1S1 2S1S3 3-S1 4S1- 5S1S1");
    }

    #[test]
    fn a_refused_or_failed_join_changes_nothing() {
        let s = store("話者1が送る");
        let state = || serde_json::to_value(s.get_recording_detail("r1").unwrap()).unwrap();
        let refused = |from: &str, into: &str, key: &str| {
            let before = state();
            let error = s.merge_speakers("r1", from, into).unwrap_err().to_string();
            assert!(error.ends_with(key), "{from} {into}: {error}");
            assert_eq!(state(), before);
        };
        for other in ["S9", "self", "S4", "S1"] {
            refused("S1", other, "error.speaker.cannot_merge");
            refused(other, "S1", "error.speaker.cannot_merge");
        }
        // This fails after the name and the lines were written.
        let sql = "CREATE TRIGGER t DELETE ON speakers BEGIN SELECT RAISE(ABORT, 'full'); END";
        run(&s, sql);
        refused("S2", "S1", "full");
        let params = serde_json::from_str(r#"{"lang":"ja"}"#).unwrap();
        s.enqueue_job("j1", "r1", "diarize", &params).unwrap();
        refused("S2", "S1", "error.segment.busy");
    }
}
