//! Lines whose speaker the user corrected by hand (schema v11, Issue #332, part of #19).
//! `replace_transcript` drops the rows with the old lines. A new speaker detection
//! (`replace_speaker_assignments`) keeps the lines, so [`carry`] keeps the corrections too
//! (ADR-0060).
use std::collections::{HashMap, HashSet};

use super::*;
use crate::diarization::{match_voices, CARRY_DISPLAY_NAME_MIN_COS};
use crate::merge::SELF_SPEAKER_ID;
use crate::room::is_room_label;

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

fn read_rows(conn: &Connection, recording_id: &str) -> Result<Vec<SpeakerCorrection>> {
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

impl SqliteStore {
    /// The corrected lines of a recording, in `idx` order.
    pub fn speaker_corrections(&self, recording_id: &str) -> Result<Vec<SpeakerCorrection>> {
        read_rows(&self.conn(), recording_id)
    }
}

/// Who speaks in a recording, before or after a new detection.
struct People {
    /// Speaker of each line, by `idx`.
    lines: HashMap<u32, Option<String>>,
    speakers: Vec<Speaker>,
    /// Voiceprints by speaker id. `self` is never detected again, so it is left out.
    voices: Vec<(String, Vec<f32>)>,
}

fn read_people(conn: &Connection, recording_id: &str) -> Result<People> {
    let lines = conn
        .prepare("SELECT idx, speaker_id FROM segments WHERE recording_id = ?1")?
        .query_map(params![recording_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let speakers = conn
        .prepare(
            "SELECT speaker_id, label, display_name FROM speakers
              WHERE recording_id = ?1 ORDER BY speaker_id",
        )?
        .query_map(params![recording_id], |r| {
            Ok(Speaker {
                id: r.get(0)?,
                label: r.get(1)?,
                display_name: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let voices = conn
        .prepare(
            "SELECT speaker_id, vector FROM speaker_embeddings
              WHERE recording_id = ?1 AND speaker_id <> ?2 ORDER BY speaker_id",
        )?
        .query_map(params![recording_id, SELF_SPEAKER_ID], |r| {
            Ok((r.get(0)?, blob_to_f32(&r.get::<_, Vec<u8>>(1)?)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(People {
        lines,
        speakers,
        voices,
    })
}

/// The corrections of a recording and its speakers, read before a new detection replaces them.
pub(super) struct BeforeRerun {
    corrections: Vec<SpeakerCorrection>,
    people: People,
}

/// `None` when nothing was corrected, so that [`carry`] has nothing to do.
pub(super) fn before_rerun(conn: &Connection, recording_id: &str) -> Result<Option<BeforeRerun>> {
    let corrections = read_rows(conn, recording_id)?;
    if corrections.is_empty() {
        return Ok(None);
    }
    Ok(Some(BeforeRerun {
        corrections,
        people: read_people(conn, recording_id)?,
    }))
}

/// Put every corrected line back on the person the user chose, under the ids of the new
/// detection (ADR-0060). Call it in the transaction of the new detection, after its lines,
/// speakers and voiceprints are written.
pub(super) fn carry(
    conn: &Connection,
    recording_id: &str,
    before: Option<BeforeRerun>,
) -> Result<()> {
    let Some(BeforeRerun {
        corrections,
        people: old,
    }) = before
    else {
        return Ok(());
    };
    let new = read_people(conn, recording_id)?;
    let corrected: HashSet<u32> = corrections.iter().map(|c| c.idx).collect();
    let mut same = same_people(&old, &new, &corrected);

    for chosen in corrections.iter().filter_map(|c| c.corrected.as_deref()) {
        let person = old.speakers.iter().find(|s| s.id == chosen);
        let name = person.and_then(|s| s.display_name.as_deref());
        match same.get(chosen) {
            // The user named this person, and the voices were too unlike to carry the name.
            Some(id) if name.is_some() => {
                conn.execute(
                    "UPDATE speakers SET display_name = ?3
                      WHERE recording_id = ?1 AND speaker_id = ?2 AND display_name IS NULL",
                    params![recording_id, id, name],
                )?;
            }
            Some(_) => {}
            // Not found again: keep the person as a speaker made by hand.
            None => {
                let label = person.map(|s| s.label.clone());
                let lang = recording::labels_lang(label.as_slice()).unwrap_or_default();
                let in_the_room = label.is_some_and(|label| is_room_label(&label));
                let kept =
                    recording::add_manual_speaker(conn, recording_id, name, in_the_room, lang)?;
                same.insert(chosen.to_string(), kept.id);
            }
        }
    }

    let new_id = |old_id: Option<&String>| old_id.and_then(|id| same.get(id).cloned());
    for c in &corrections {
        let Some(detected) = new.lines.get(&c.idx) else {
            conn.execute(
                "DELETE FROM speaker_corrections WHERE recording_id = ?1 AND idx = ?2",
                params![recording_id, c.idx],
            )?;
            continue;
        };
        let at_the_mic = |id: &Option<String>| {
            let label = |id: &str| old.speakers.iter().find(|s| s.id == id).map(|s| &s.label);
            id.as_deref().is_some_and(|id| {
                id == SELF_SPEAKER_ID || label(id).is_some_and(|l| is_room_label(l))
            })
        };
        let predicted = if at_the_mic(&c.predicted) != at_the_mic(&c.corrected) {
            // The detection takes the track of a line from its speaker now, so it says nothing
            // about a line that was moved to the other track (ADR-0085).
            // NULL when the predicted person was not found again: nobody is made by hand for a
            // person the user did not choose.
            new_id(c.predicted.as_ref())
        } else {
            detected.clone()
        };
        let chosen = new_id(c.corrected.as_ref());
        conn.execute(
            "UPDATE segments SET speaker_id = ?3 WHERE recording_id = ?1 AND idx = ?2",
            params![recording_id, c.idx, chosen],
        )?;
        conn.execute(
            "UPDATE speaker_corrections SET predicted = ?3, corrected = ?4
              WHERE recording_id = ?1 AND idx = ?2",
            params![recording_id, c.idx, predicted, chosen],
        )?;
    }
    Ok(())
}

/// The id with the highest count, or `None` on a tie.
fn clear_winner<'a>(counts: impl Iterator<Item = (&'a str, usize)>) -> Option<&'a str> {
    let mut counts: Vec<_> = counts.collect();
    counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    match counts[..] {
        [(first, n), (_, next), ..] if n > next => Some(first),
        [(only, _)] => Some(only),
        _ => None,
    }
}

/// Which new speaker is the same person as an old one, by old id. An old speaker without an
/// entry was not found again. No new speaker who carries another person's name is returned.
///
/// 1. `self` is `self`.
/// 2. The new speaker with the old one's display name. When several people share the name, the
///    closest voice among them, or else the first whom no other namesake matched.
/// 3. The new speaker who got most of the old one's lines, if most of its lines came from the old
///    one. A tie does not count, and neither do lines the user corrected: the detection had them
///    wrong.
/// 4. The closest voice among those who are left, by the rule that also carries names over.
fn same_people(old: &People, new: &People, corrected: &HashSet<u32>) -> HashMap<String, String> {
    let mut same: HashMap<String, String> = HashMap::new();
    let pick = |voices: &[(String, Vec<f32>)], keep: &dyn Fn(&String) -> bool| {
        let kept = voices.iter().filter(|(id, _)| keep(id));
        kept.cloned().collect::<Vec<_>>()
    };
    let has_self = |people: &People| people.speakers.iter().any(|s| s.id == SELF_SPEAKER_ID);
    if has_self(old) && has_self(new) {
        same.insert(SELF_SPEAKER_ID.into(), SELF_SPEAKER_ID.into());
    }
    for person in old.speakers.iter().filter(|s| s.id != SELF_SPEAKER_ID) {
        let Some(name) = person.display_name.as_deref() else {
            continue;
        };
        let namesakes = |people: &People| -> Vec<String> {
            let named = people
                .speakers
                .iter()
                .filter(|s| s.id != SELF_SPEAKER_ID && s.display_name.as_deref() == Some(name));
            named.map(|s| s.id.clone()).collect()
        };
        let (old_ids, new_ids) = (namesakes(old), namesakes(new));
        let from = pick(&old.voices, &|id| old_ids.contains(id));
        let to = pick(&new.voices, &|id| new_ids.contains(id));
        let pairs = match_voices(&from, &to, CARRY_DISPLAY_NAME_MIN_COS);
        let own = pairs.iter().find(|(oi, _)| from[*oi].0 == person.id);
        // Without a voice match, a namesake whom nobody else matched.
        let free = |id: &&String| !pairs.iter().any(|(_, ni)| to[*ni].0 == **id);
        let twin = own
            .map(|(_, ni)| to[*ni].0.clone())
            .or_else(|| new_ids.iter().find(free).cloned());
        if let Some(twin) = twin {
            same.insert(person.id.clone(), twin);
        }
    }

    // Lines that moved from an old speaker to a new one.
    let mut moved: HashMap<(&str, &str), usize> = HashMap::new();
    for (idx, from) in &old.lines {
        let to = new.lines.get(idx).and_then(Option::as_deref);
        if let (Some(from), Some(to), false) = (from.as_deref(), to, corrected.contains(idx)) {
            *moved.entry((from, to)).or_default() += 1;
        }
    }
    let unnamed: HashSet<&str> = new
        .speakers
        .iter()
        .filter(|s| s.display_name.is_none() && s.id != SELF_SPEAKER_ID)
        .map(|s| s.id.as_str())
        .collect();
    for person in &old.speakers {
        let given = moved.iter().filter(|((from, _), _)| *from == person.id);
        let Some(to) = clear_winner(given.map(|((_, to), n)| (*to, *n))) else {
            continue;
        };
        let got = moved.iter().filter(|((_, t), _)| *t == to);
        let owner = clear_winner(got.map(|((from, _), n)| (*from, *n)));
        if owner == Some(person.id.as_str()) && unnamed.contains(to) {
            same.entry(person.id.clone()).or_insert(to.to_string());
        }
    }

    // Only the people who are left on both sides, so that nobody who already has a match uses up
    // the voice of somebody else.
    let from = pick(&old.voices, &|id| !same.contains_key(id));
    let to = pick(&new.voices, &|id| {
        unnamed.contains(id.as_str()) && !same.values().any(|taken| taken == id)
    });
    for (oi, ni) in match_voices(&from, &to, CARRY_DISPLAY_NAME_MIN_COS) {
        same.insert(from[oi].0.clone(), to[ni].0.clone());
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speaker(id: &str) -> Speaker {
        Speaker {
            id: id.into(),
            label: format!("話者{}", id.trim_start_matches('S')),
            display_name: None,
        }
    }

    /// One line per id; "-" is a line without a speaker.
    fn transcript(ids: &[&str]) -> Transcript {
        let segments = ids
            .iter()
            .enumerate()
            .map(|(i, id)| Segment {
                idx: i as u32,
                start_ms: i as u64 * 1000,
                end_ms: i as u64 * 1000 + 1000,
                text: format!("発言{i}"),
                speaker_id: (*id != "-").then(|| id.to_string()),
            })
            .collect();
        Transcript {
            language: Some("ja".into()),
            segments,
        }
    }

    /// r1: lines S1, S2, S1 with speakers S1 and S2.
    fn store() -> SqliteStore {
        seed(SqliteStore::open_in_memory().unwrap())
    }

    fn seed(s: SqliteStore) -> SqliteStore {
        seed_lines(s, &["S1", "S2", "S1"], &[speaker("S1"), speaker("S2")])
    }

    fn seed_lines(s: SqliteStore, ids: &[&str], speakers: &[Speaker]) -> SqliteStore {
        let rec = Recording {
            id: "r1".into(),
            source_type: SourceType::File,
            title: None,
            duration_ms: 3000,
            sample_rate: 16000,
            created_at: "2026-12-22T10:00:00Z".into(),
        };
        s.save_recording(&rec, &transcript(ids), speakers).unwrap();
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

    // --- A new detection (ADR-0060) ---

    fn lines_with(ids: &[&str], speakers: &[Speaker]) -> SqliteStore {
        seed_lines(SqliteStore::open_in_memory().unwrap(), ids, speakers)
    }

    fn named(id: &str, name: &str) -> Speaker {
        Speaker {
            display_name: Some(name.into()),
            ..speaker(id)
        }
    }

    /// What the job does after a new detection. `speakers` hold the names that were carried over.
    fn rerun(s: &SqliteStore, ids: &[&str], speakers: &[Speaker], voices: &[(&str, [f32; 2])]) {
        let voices: Vec<_> = voices
            .iter()
            .map(|(id, v)| crate::diarization::SpeakerEmbedding {
                speaker_id: id.to_string(),
                vector: v.to_vec(),
                duration_ms: 10_000,
            })
            .collect();
        s.replace_speaker_assignments("r1", &transcript(ids), speakers, &voices, "m", &[])
            .unwrap();
    }

    /// Speaker of each line, "-" for none.
    fn lines(s: &SqliteStore) -> Vec<String> {
        let detail = s.get_recording_detail("r1").unwrap().unwrap();
        let ids = detail.transcript.segments.into_iter().map(|l| l.speaker_id);
        ids.map(|id| id.unwrap_or("-".into())).collect()
    }

    /// (id, label, name, made by hand)
    fn speakers(s: &SqliteStore) -> Vec<(String, String, Option<String>, bool)> {
        s.conn()
            .prepare("SELECT speaker_id, label, display_name, manual FROM speakers ORDER BY 1")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }

    #[test]
    fn a_speaker_made_by_hand_can_have_a_line_without_a_correction() {
        let two = [speaker("S1"), speaker("S2")];
        let s = lines_with(&["S2", "S1", "S1"], &two);
        s.set_segment_speaker("r1", 0, Some("S1")).unwrap();
        s.set_segment_speaker("r1", 1, Some("S2")).unwrap();
        // S2 is not found again, and is kept as a speaker made by hand.
        rerun(&s, &["S1", "S1", "S1"], &two[..1], &[]);
        let by_hand = speakers(&s).into_iter().find(|p| p.3).unwrap().0;
        assert_eq!(lines(&s), ["S1", by_hand.as_str(), "S1"]);
        let corrections_only = || s.speakers_of_corrections_only("r1").unwrap();
        assert_eq!(corrections_only(), std::slice::from_ref(&by_hand));
        // The user takes back a correction, so this line is no longer one.
        s.conn()
            .execute(
                "INSERT INTO speaker_corrections (recording_id, idx, predicted, corrected)
                 VALUES ('r1', 0, ?1, 'S1')
                 ON CONFLICT DO UPDATE SET predicted = ?1",
                [&by_hand],
            )
            .unwrap();
        s.set_segment_speaker("r1", 0, Some(&by_hand)).unwrap();
        assert!(corrections_only().is_empty());
        // Without any line, only a name is left.
        s.rename_speaker("r1", &by_hand, Some("田中")).unwrap();
        s.set_segment_speaker("r1", 0, Some("S1")).unwrap();
        s.set_segment_speaker("r1", 1, Some("S1")).unwrap();
        assert!(speakers(&s).iter().any(|p| p.0 == by_hand));
        assert!(corrections_only().is_empty());
    }

    #[test]
    fn a_new_detection_keeps_the_choice_under_the_new_id() {
        let two = [speaker("S1"), speaker("S2")];
        let s = lines_with(&["S1", "S1", "S1", "S2", "S2"], &two);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        s.set_segment_speaker("r1", 1, None).unwrap();
        s.conn()
            .execute("UPDATE speaker_corrections SET corrected_at = 'then'", [])
            .unwrap();
        // The ids are swapped, and line 2 changes sides on its own.
        rerun(&s, &["S2", "S2", "S1", "S1", "S1"], &two, &[]);
        assert_eq!(lines(&s), ["S1", "-", "S1", "S1", "S1"]);
        assert_eq!(
            rows(&s),
            vec![(0, some("S2"), some("S1")), (1, some("S2"), None)]
        );
        let kept = s.speaker_corrections("r1").unwrap();
        assert!(kept.iter().all(|c| c.corrected_at == "then"));
        assert_eq!(speakers(&s).len(), 2);
        // Back to what the new detection said: no longer a correction.
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        assert_eq!(rows(&s), vec![(1, some("S2"), None)]);
    }

    #[test]
    fn without_corrections_a_new_detection_is_taken_as_it_is() {
        let s = store();
        rerun(&s, &["S2", "-", "S1"], &[speaker("S1"), speaker("S2")], &[]);
        assert_eq!(lines(&s), ["S2", "-", "S1"]);
        assert!(rows(&s).is_empty());
    }

    #[test]
    fn a_person_who_is_not_found_again_stays_as_a_speaker_made_by_hand() {
        let s = lines_with(
            &["S1", "S1", "S1", "S1"],
            &[speaker("S1"), named("S2", "田中")],
        );
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        s.set_segment_speaker("r1", 2, Some("S2")).unwrap();
        for _ in 0..2 {
            // Twice: the second time the person has no detected line and no voice at all.
            rerun(&s, &["S1", "S1", "S1", "S1"], &[speaker("S1")], &[]);
            assert_eq!(lines(&s), ["S2", "S1", "S2", "S1"]);
            assert_eq!(
                speakers(&s),
                vec![
                    ("S1".into(), "話者1".into(), None, false),
                    ("S2".into(), "話者2".into(), some("田中"), true),
                ]
            );
            assert_eq!(
                rows(&s),
                vec![(0, some("S1"), some("S2")), (2, some("S1"), some("S2"))]
            );
        }
    }

    #[test]
    fn two_people_who_became_one_go_to_the_one_with_more_lines() {
        let two = [speaker("S1"), speaker("S2")];
        // S2 has one line of its own: the merged speaker is S1, so S2 is kept by hand.
        let s = lines_with(&["S1", "S1", "S1", "S2"], &two);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        rerun(&s, &["S1", "S1", "S1", "S1"], &two[..1], &[]);
        assert_eq!(lines(&s), ["S2", "S1", "S1", "S1"]);
        // S2 has more lines: the merged speaker is S2.
        let s = lines_with(&["S1", "S1", "S2", "S2"], &two);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        rerun(&s, &["S1", "S1", "S1", "S1"], &two[..1], &[]);
        assert_eq!(lines(&s), ["S1", "S1", "S1", "S1"]);
        assert_eq!(rows(&s), vec![(0, some("S1"), some("S1"))]);
    }

    #[test]
    fn names_come_before_lines_and_another_name_is_never_taken() {
        // By name, Tanaka is now S1 although Tanaka's old line went to S2.
        let s = lines_with(&["S1", "S2"], &[speaker("S1"), named("S2", "田中")]);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        rerun(
            &s,
            &["S2", "S2"],
            &[named("S1", "田中"), speaker("S2")],
            &[],
        );
        assert_eq!(lines(&s), ["S1", "S2"]);
        // The former S2 lines went to a speaker now called Suzuki.
        let s = lines_with(&["S1", "S2"], &[speaker("S1"), speaker("S2")]);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        rerun(&s, &["S1", "S1"], &[named("S1", "鈴木")], &[]);
        assert_eq!(lines(&s), ["S2", "S1"]);
        assert_eq!(speakers(&s)[1].2, None);
    }

    #[test]
    fn the_voice_tells_two_people_with_the_same_name_apart() {
        let two = [named("S1", "田中"), named("S2", "田中")];
        let voices = [("S1", [1., 0.]), ("S2", [0., 1.])];
        let s = lines_with(&["S1", "S1", "S2"], &two);
        rerun(&s, &["S1", "S1", "S2"], &two, &voices);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        rerun(&s, &["S1", "S1", "S2"], &two, &voices);
        assert_eq!(lines(&s), ["S2", "S1", "S2"]);
        // Only the first one is found: the line does not go back to the person it was moved from.
        rerun(&s, &["S1", "S1", "S1"], &two[..1], &voices[..1]);
        assert_eq!(lines(&s), ["S2", "S1", "S1"]);
        assert_eq!(speakers(&s)[1].2, some("田中"));
        assert!(speakers(&s)[1].3);
    }

    #[test]
    fn a_name_that_the_voice_did_not_carry_goes_with_the_lines() {
        let s = lines_with(
            &["S1", "S1", "S2", "S2"],
            &[speaker("S1"), named("S2", "田中")],
        );
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        let two = [speaker("S1"), speaker("S2")];
        rerun(&s, &["S1", "S1", "S2", "S2"], &two, &[]);
        assert_eq!(lines(&s), ["S2", "S1", "S2", "S2"]);
        assert_eq!(speakers(&s)[1].2, some("田中"));
        assert!(!speakers(&s)[1].3);
    }

    #[test]
    fn the_voice_decides_when_no_line_does() {
        let two = [speaker("S1"), speaker("S2")];
        let s = lines_with(&["S1", "S1", "S1"], &two);
        rerun(
            &s,
            &["S1", "S1", "S1"],
            &two,
            &[("S1", [1., 0.]), ("S2", [0., 1.])],
        );
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        rerun(
            &s,
            &["S2", "S2", "S2"],
            &two,
            &[("S1", [0., 1.]), ("S2", [1., 0.])],
        );
        assert_eq!(lines(&s), ["S1", "S2", "S2"]);
        assert_eq!(speakers(&s).len(), 2);
    }

    #[test]
    fn the_voice_decides_when_two_people_gave_a_speaker_as_many_lines() {
        let two = [speaker("S1"), speaker("S2")];
        let s = lines_with(&["S1", "S1", "S2"], &two);
        let before = [("S1", [1., 0.]), ("S2", [0., 1.])];
        rerun(&s, &["S1", "S1", "S2"], &two, &before);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        rerun(&s, &["S1", "S1", "S1"], &two[..1], &[("S1", [0., 1.])]);
        assert_eq!(lines(&s), ["S1", "S1", "S1"]);
        assert_eq!(speakers(&s).len(), 1);
    }

    #[test]
    fn a_person_matched_by_lines_does_not_use_up_another_voice() {
        // S1 has all detected lines and S2 has a voice only.
        let two = [speaker("S1"), speaker("S2")];
        let s = lines_with(&["S1", "S1", "S1"], &two);
        let before = [("S1", [1., 0.]), ("S2", [0.8, 0.6])];
        rerun(&s, &["S1", "S1", "S1"], &two, &before);
        s.set_segment_speaker("r1", 0, Some("S2")).unwrap();
        // The lines say S1 is S1, although the voice of S1 is closest to the new S2.
        let after = [("S1", [0., 1.]), ("S2", [1., 0.])];
        rerun(&s, &["S1", "S1", "S1"], &two, &after);
        assert_eq!(lines(&s), ["S2", "S1", "S1"]);
        assert_eq!(speakers(&s).len(), 2);
        assert!(!speakers(&s)[1].3);
    }

    #[test]
    fn nobody_changes_a_speaker_while_a_detection_waits_or_runs() {
        let s = store();
        let params = crate::store::JobParams {
            diarize: true,
            stt_lang: None,
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
            lang: "ja".into(),
        };
        s.enqueue_job("j1", "r1", "diarize", &params).unwrap();
        for step in 0..2 {
            let busy = |e: crate::error::CoreError| e.to_string().ends_with("error.segment.busy");
            assert!(busy(
                s.set_segment_speaker("r1", 0, Some("S2")).unwrap_err()
            ));
            let new = s.set_segment_new_speaker("r1", 0, crate::lang::Lang::Ja);
            assert!(busy(new.unwrap_err()));
            if step == 0 {
                s.set_job_running("j1").unwrap();
            }
        }
        assert_eq!(lines(&s), ["S1", "S2", "S1"]);
        s.set_job_done("j1").unwrap();
        assert!(s.set_segment_speaker("r1", 0, Some("S2")).unwrap().changed);
    }

    #[test]
    fn a_line_moved_to_self_forgets_a_predicted_person_who_is_gone() {
        let me = speaker(SELF_SPEAKER_ID);
        let people = [me, speaker("S1"), speaker("S2")];
        let s = lines_with(&["self", "S1", "S2"], &people);
        s.set_segment_speaker("r1", 2, Some("self")).unwrap();
        rerun(&s, &["self", "S1", "self"], &people[..2], &[]);
        assert_eq!(lines(&s), ["self", "S1", "self"]);
        assert_eq!(rows(&s), vec![(2, None, some("self"))]);
        assert_eq!(speakers(&s).len(), 2);
    }

    #[test]
    fn a_meeting_keeps_lines_moved_to_and_from_the_users_own_speaker() {
        let me = Speaker {
            label: "あなた".into(),
            ..speaker(SELF_SPEAKER_ID)
        };
        let guest = |id: &str, label: &str| Speaker {
            label: label.into(),
            ..speaker(id)
        };
        let people = [me, guest("S1", "相手1"), guest("S2", "相手2")];
        let s = lines_with(&["self", "self", "S1", "S1", "S2"], &people);
        s.set_segment_speaker("r1", 0, Some("S1")).unwrap();
        s.set_segment_speaker("r1", 2, Some("self")).unwrap();
        // The detection leaves line 2 on `self`, and finds nobody for the microphone's line 0.
        rerun(&s, &["-", "self", "self", "S2", "S1"], &people, &[]);
        assert_eq!(lines(&s), ["S2", "self", "self", "S2", "S1"]);
        assert_eq!(
            rows(&s),
            vec![(0, some("self"), some("S2")), (2, some("S2"), some("self"))]
        );
    }
    #[test]
    fn only_a_correction_to_the_other_track_keeps_the_predicted_person() {
        let labelled = |id: &str, label: &str| Speaker {
            label: label.into(),
            ..speaker(id)
        };
        let people = [
            labelled(SELF_SPEAKER_ID, "あなた"),
            labelled("S1", "相手1"),
            labelled("S2", "同席者2"),
        ];
        let s = lines_with(&["S2", "S2", "S1", "self", "self"], &people);
        // From somebody in the room to a guest, and from the user to somebody in the room.
        s.set_segment_speaker("r1", 0, Some("S1")).unwrap();
        s.set_segment_speaker("r1", 3, Some("S2")).unwrap();
        // The detection looks for line 0 among the guests, and now agrees about line 3.
        rerun(&s, &["-", "S2", "S1", "S2", "self"], &people, &[]);
        assert_eq!(lines(&s), ["S1", "S2", "S1", "S2", "self"]);
        assert_eq!(
            rows(&s),
            vec![(0, some("S2"), some("S1")), (3, some("S2"), some("S2"))]
        );
    }
}
