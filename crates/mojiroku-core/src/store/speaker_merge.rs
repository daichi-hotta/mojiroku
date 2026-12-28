//! Join two speakers of a recording who are the same person (Issue #602).
use super::recording::{refuse_while_busy, MARK_EDITED};
use super::speaker::{read_speakers, set_name};
use super::*;
use crate::merge::SELF_SPEAKER_ID;
use crate::room::is_room_label;
use crate::summarize::names::has_label;

/// A saved voiceprint: its vector, model and duration in ms.
type Voice = (Vec<f32>, String, i64);

fn read_voice(tx: &Connection, recording_id: &str, speaker_id: &str) -> Result<Option<Voice>> {
    Ok(tx
        .query_row(
            "SELECT vector, model, duration_ms FROM speaker_embeddings
              WHERE recording_id = ?1 AND speaker_id = ?2",
            params![recording_id, speaker_id],
            |r| Ok((blob_to_f32(&r.get::<_, Vec<u8>>(0)?), r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

/// The average by duration. Vectors of different models cannot be compared, so the longer one stays.
fn join_voices(from: Voice, into: Voice) -> Voice {
    if from.1 != into.1 || from.0.len() != into.0.len() {
        return if from.2 > into.2 { from } else { into };
    }
    let weighted = |(vector, _, ms): &Voice| -> Vec<f32> {
        vector.iter().map(|x| x * (*ms).max(1) as f32).collect()
    };
    let vector = l2_mean(&[weighted(&from), weighted(&into)]);
    (vector, into.1, from.2 + into.2)
}

impl SqliteStore {
    /// Give everything of the speaker `from` to `into` and remove `from`, in one transaction.
    ///
    /// The error is `error.speaker.cannot_merge` when one of them is missing, both are the same, one is
    /// `self`, or only one of them is in the room: a new detection takes the track of a line from its
    /// speaker (ADR-0085). It is `error.segment.busy` while a job runs on the recording.
    pub fn merge_speakers(&self, recording_id: &str, from: &str, into: &str) -> Result<()> {
        let mut conn = self.conn();
        // Dropping the transaction rolls it back.
        let tx = conn.transaction()?;
        refuse_while_busy(&tx, recording_id)?;
        let speakers = read_speakers(&tx, recording_id)?;
        let find = |id: &str| {
            speakers
                .iter()
                .find(|s| s.id == id && id != SELF_SPEAKER_ID)
        };
        let pair = find(from).zip(find(into)).filter(|(gone, stays)| {
            from != into && is_room_label(&gone.label) == is_room_label(&stays.label)
        });
        let (gone, stays) =
            pair.ok_or_else(|| CoreError::Db("error.speaker.cannot_merge".to_string()))?;

        // While `from` is still there, so that an owner such as 「話者2と3」 becomes one name.
        if stays.display_name.is_none() && gone.display_name.is_some() {
            set_name(&tx, recording_id, into, gone.display_name.as_deref())?;
        }
        let voice = |id: &str| read_voice(&tx, recording_id, id);
        if let (Some(voice), Some(own)) = (voice(from)?, voice(into)?) {
            let (vector, model, duration_ms) = join_voices(voice, own);
            tx.execute(
                "UPDATE speaker_embeddings SET vector = ?3, model = ?4, duration_ms = ?5
                  WHERE recording_id = ?1 AND speaker_id = ?2",
                params![recording_id, into, f32_to_blob(&vector), model, duration_ms],
            )?;
        }
        // Corrections between the two are none any more. Those of other people stay, also one that a
        // new detection agreed with (`predicted` = `corrected`, ADR-0060).
        tx.execute(
            "DELETE FROM speaker_corrections WHERE recording_id = ?1
                AND ?2 IN (predicted, corrected)
                AND predicted IN (?2, ?3) AND corrected IN (?2, ?3)",
            params![recording_id, from, into],
        )?;
        // OR IGNORE: a voiceprint or link that `into` has stays, and the one of `from` is deleted below.
        for (table, column) in [
            ("segments", "speaker_id"),
            ("speaker_embeddings", "speaker_id"),
            ("speaker_matches", "speaker_id"),
            ("speaker_corrections", "predicted"),
            ("speaker_corrections", "corrected"),
        ] {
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
        // The next speaker made by hand can get the number of `from`. Minutes that still have it must
        // not take that person's name, as in `set_segment_speaker`.
        let minutes: Vec<(i64, String)> = tx
            .prepare("SELECT id, content FROM summaries WHERE recording_id = ?1")?
            .query_map(params![recording_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, _) in minutes.iter().filter(|(_, text)| has_label(text, gone)) {
            tx.execute("UPDATE summaries SET stale = 1 WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(())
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

    const NAMES: &str = "speaker_id || label || COALESCE(display_name, '')";

    #[test]
    fn lines_and_a_missing_name_move_and_the_others_stay() {
        let s = store("話者1が送る");
        s.merge_speakers("r1", "S2", "S1").unwrap();
        assert_eq!(list(&s, "speaker_id", "segments"), "S1 S1 S3");
        let left = "S1相手1田中 S3相手3 S4同席者4 selfあなた";
        assert_eq!(list(&s, NAMES, "speakers"), left);
        assert_eq!(list(&s, "content || stale", "summaries"), "田中が送る2");
        assert_eq!(list(&s, "idx", "speaker_corrections"), "");
        // A name that is there stays.
        s.rename_speaker("r1", "S3", Some("鈴木")).unwrap();
        s.merge_speakers("r1", "S1", "S3").unwrap();
        let left = "S3相手3鈴木 S4同席者4 selfあなた";
        assert_eq!(list(&s, NAMES, "speakers"), left);
    }

    #[test]
    fn a_new_speaker_with_the_old_number_does_not_get_into_the_minutes() {
        let s = store("話者3が送る");
        run(&s, "DELETE FROM speakers WHERE speaker_id = 'S4'");
        s.merge_speakers("r1", "S3", "S1").unwrap();
        let new = s.set_segment_new_speaker("r1", 0, crate::lang::Lang::Ja);
        assert_eq!(new.unwrap().id, "S3");
        s.rename_speaker("r1", "S3", Some("佐藤")).unwrap();
        assert_eq!(list(&s, "content || stale", "summaries"), "話者3が送る1");
    }

    #[test]
    fn the_voiceprint_is_the_average_by_duration() {
        // 3 : 4 has the length 5.
        for (from, into, expected, vector) in [
            (Some(("m", 4000)), Some(("m", 3000)), "S1m7000", [0.6, 0.8]),
            (Some(("m", 4000)), None, "S1m4000", [0., 1.]),
            (None, Some(("m", 3000)), "S1m3000", [1., 0.]),
            (Some(("x", 4000)), Some(("m", 3000)), "S1x4000", [0., 1.]),
            (Some(("x", 2000)), Some(("m", 3000)), "S1m3000", [1., 0.]),
        ] {
            let s = store("");
            for (id, vector, voice) in [("S2", [0., 1.], from), ("S1", [1., 0.], into)] {
                let Some((model, duration_ms)) = voice else {
                    continue;
                };
                let voice = crate::diarization::SpeakerEmbedding {
                    speaker_id: id.into(),
                    vector: vector.to_vec(),
                    duration_ms,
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
    fn a_link_moves_only_to_a_speaker_without_one() {
        let s = store("");
        s.link_speaker("r1", "S2", "P2", 0.9).unwrap();
        s.merge_speakers("r1", "S2", "S1").unwrap();
        let links = || list(&s, "speaker_id || library_id", "speaker_matches");
        assert_eq!(links(), "S1P2");
        s.link_speaker("r1", "S3", "P1", 0.9).unwrap();
        s.merge_speakers("r1", "S1", "S3").unwrap();
        assert_eq!(links(), "S3P1");
    }

    #[test]
    fn corrections_follow_and_those_between_the_two_go() {
        let s = store("");
        run(
            &s,
            "INSERT INTO speaker_corrections (recording_id, idx, predicted, corrected) VALUES
             ('r1', 0, 'S2', 'S1'), ('r1', 1, 'S1', 'S2'), ('r1', 2, 'S2', 'S3'),
             ('r1', 3, NULL, 'S2'), ('r1', 4, 'S2', NULL), ('r1', 5, 'S3', 'S3')",
        );
        s.merge_speakers("r1", "S2", "S1").unwrap();
        let value = "idx || COALESCE(predicted, '-') || COALESCE(corrected, '-')";
        let rows = list(&s, value, "speaker_corrections");
        assert_eq!(rows, "2S1S3 3-S1 4S1- 5S3S3");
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
