//! Speaker names and cross-meeting voiceprint matching (ADR-0018).
use super::participant::read_participants;
use super::*;
use crate::summarize::minutes::{known_value, todos_without_unknown_details};
use crate::summarize::names::{
    has_label, may_have_name, name_as_owner, name_in_text, names_as_owners, names_as_owners_in_text,
};

/// Set or clear a speaker's name, and bring the saved minutes and to-dos in line (Issue #551).
pub(super) fn set_name(
    tx: &Connection,
    recording_id: &str,
    speaker_id: &str,
    name: Option<&str>,
) -> Result<()> {
    let before = display_name(tx, recording_id, speaker_id)?;
    tx.execute(
        "UPDATE speakers SET display_name = ?3 WHERE recording_id = ?1 AND speaker_id = ?2",
        params![recording_id, speaker_id, name],
    )?;
    follow_name(tx, recording_id, speaker_id, before.as_deref(), None)
}

fn display_name(tx: &Connection, recording_id: &str, speaker_id: &str) -> Result<Option<String>> {
    let name = tx
        .query_row(
            "SELECT display_name FROM speakers WHERE recording_id = ?1 AND speaker_id = ?2",
            params![recording_id, speaker_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(name.flatten())
}

/// Bring minutes in line that were made when the speaker was called `before`: all of the recording, or
/// `only` this summary.
///
/// A first name replaces the label there. Minutes that may have an earlier name are marked out of date
/// instead, because somebody else in the meeting can have said that name. Minutes from before the
/// speakers were numbered anew (`stale` is 1) stay as they are. `stale` is 3 when a label that is left is
/// the only reason, and goes back to 0 with the last one.
pub(super) fn follow_name(
    tx: &Connection,
    recording_id: &str,
    speaker_id: &str,
    before: Option<&str>,
    only: Option<i64>,
) -> Result<()> {
    let name = display_name(tx, recording_id, speaker_id)?;
    if before == name.as_deref() {
        return Ok(());
    }
    let minutes: Vec<(i64, String)> = tx
        .prepare(
            "SELECT id, content FROM summaries
             WHERE recording_id = ?1 AND stale <> 1 AND id = COALESCE(?2, id)",
        )?
        .query_map(params![recording_id, only], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let speakers = read_speakers(tx, recording_id)?;
    let Some(speaker) = speakers.iter().find(|s| s.id == speaker_id) else {
        return Ok(());
    };
    for (id, content) in minutes {
        let wrong = match (before, &name) {
            (Some(before), _) => {
                let owned = |(_, text, owner, _): &Item| {
                    may_have_name(text, before)
                        || owner.as_deref().is_some_and(|o| may_have_name(o, before))
                };
                may_have_name(&content, before) || read_items(tx, id)?.iter().any(owned)
            }
            (None, Some(name)) => {
                let new = put_name(tx, id, content, speaker, name, &speakers)?;
                // Naming one of 「話者2と3」 leaves the label until the other has a name too.
                // 「相手2（営業）」 as a name has the label 「相手2」 in it.
                let has_label = |s: &Speaker| {
                    let name = s.display_name.as_deref().filter(|name| !name.is_empty());
                    name.is_some_and(|name| has_label(&new.replace(name, " "), s))
                };
                let left = has_label(speaker);
                let any_left = left || speakers.iter().any(has_label);
                tx.execute(
                    "UPDATE summaries SET stale = CASE WHEN stale = 0 AND ?2 THEN 3
                       WHEN stale = 3 AND NOT ?3 THEN 0 ELSE stale END WHERE id = ?1",
                    params![id, left, any_left],
                )?;
                false
            }
            (None, None) => false,
        };
        if wrong {
            tx.execute("UPDATE summaries SET stale = 2 WHERE id = ?1", params![id])?;
        }
    }
    Ok(())
}

/// A saved to-do: its row, text, owner and due time.
type Item = (i64, String, Option<String>, Option<String>);

fn read_items(tx: &Connection, summary_id: i64) -> Result<Vec<Item>> {
    Ok(tx
        .prepare("SELECT id, text, assignee, due FROM action_items WHERE summary_id = ?1")?
        .query_map(params![summary_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Write `name` over the label of a speaker in one summary and its to-dos, and return the new text.
/// `speakers` are all of the recording, for an owner such as 「話者2と3」.
fn put_name(
    tx: &Connection,
    summary_id: i64,
    content: String,
    speaker: &Speaker,
    name: &str,
    speakers: &[Speaker],
) -> Result<String> {
    let new = name_in_text(&content, speaker, name).unwrap_or(content);
    let new = names_as_owners_in_text(&new, speakers).unwrap_or(new);
    tx.execute(
        "UPDATE summaries SET content = ?2 WHERE id = ?1",
        params![summary_id, new],
    )?;
    for (item, text, owner, due) in read_items(tx, summary_id)? {
        let owner = owner.map(|o| name_as_owner(&o, speaker, name).unwrap_or(o));
        let owner = owner.map(|o| names_as_owners(&o, speakers).unwrap_or(o));
        let text = name_in_text(&text, speaker, name).unwrap_or(text);
        let due = due.map(|d| name_in_text(&d, speaker, name).unwrap_or(d));
        tx.execute(
            "UPDATE action_items SET text = ?2, assignee = ?3, due = ?4 WHERE id = ?1",
            params![item, text, owner, due],
        )?;
    }
    Ok(new)
}

pub(super) fn read_speakers(tx: &Connection, recording_id: &str) -> Result<Vec<Speaker>> {
    Ok(tx
        .prepare("SELECT speaker_id, label, display_name FROM speakers WHERE recording_id = ?1")?
        .query_map(params![recording_id], |r| {
            Ok(Speaker {
                id: r.get(0)?,
                label: r.get(1)?,
                display_name: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Bring the minutes of earlier versions in line with new ones (schema v17): the names that the speakers
/// already have take the place of their labels, as [`follow_name`] does when a name is given, and
/// 「不明」 or "TBD" is no owner and no due time. No minutes are marked out of date here.
pub(super) fn update_old_minutes(tx: &Connection) -> Result<()> {
    // First, because the user can have named a voice 「不明」.
    let minutes: Vec<(i64, String)> = tx
        .prepare("SELECT id, content FROM summaries WHERE template_id = 'minutes'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, content) in minutes {
        let new = todos_without_unknown_details(&content, None);
        tx.execute(
            "UPDATE summaries SET content = ?2 WHERE id = ?1",
            params![id, new],
        )?;
    }
    for column in ["assignee", "due"] {
        let values: Vec<String> = tx
            .prepare(&format!(
                "SELECT DISTINCT {column} FROM action_items WHERE {column} IS NOT NULL"
            ))?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for value in values.iter().filter(|value| known_value(value).is_none()) {
            tx.execute(
                &format!("UPDATE action_items SET {column} = NULL WHERE {column} = ?1"),
                params![value],
            )?;
        }
    }
    let minutes: Vec<(i64, String)> = tx
        .prepare("SELECT id, recording_id FROM summaries WHERE stale <> 1")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, recording_id) in minutes {
        let mut speakers = read_speakers(tx, &recording_id)?;
        // These minutes never had the labels from the screen.
        for speaker in &mut speakers {
            speaker.label.clear();
        }
        for speaker in &speakers {
            let Some(name) = speaker.display_name.as_deref() else {
                continue;
            };
            let content: String = tx.query_row(
                "SELECT content FROM summaries WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            // 「自分（佐藤）」 has the label 「自分」 in it, and minutes that have it already would get it twice.
            if has_label(name, speaker) && content.contains(name) {
                continue;
            }
            put_name(tx, id, content, speaker, name, &speakers)?;
        }
    }
    Ok(())
}

/// The library people linked to a speaker of each recording, for the rows of the history. As many recordings as
/// `list_library_speakers` counts.
pub(super) fn all_people(conn: &Connection) -> Result<HashMap<String, Vec<String>>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT recording_id, library_id FROM speaker_matches ORDER BY recording_id, library_id",
    )?;
    let mut people: HashMap<String, Vec<String>> = HashMap::new();
    for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (recording, person) = row?;
        people.entry(recording).or_default().push(person);
    }
    Ok(people)
}

impl SqliteStore {
    /// Update a speaker's display name, also in the saved minutes: see [`set_name`].
    pub fn rename_speaker(
        &self,
        recording_id: &str,
        speaker_id: &str,
        display_name: Option<&str>,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        set_name(&tx, recording_id, speaker_id, display_name)?;
        tx.commit()?;
        Ok(())
    }

    /// Save L2-normalized speaker centroids.
    pub fn save_speaker_embeddings(
        &self,
        recording_id: &str,
        embeddings: &[crate::diarization::SpeakerEmbedding],
        model: &str,
    ) -> Result<()> {
        if embeddings.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO speaker_embeddings
                   (recording_id, speaker_id, vector, model, duration_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for e in embeddings {
                stmt.execute(params![
                    recording_id,
                    e.speaker_id,
                    f32_to_blob(&e.vector),
                    model,
                    e.duration_ms as i64,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Register a person using an app-generated ID.
    pub fn add_library_speaker(&self, id: &str, name: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO speaker_library (id, name) VALUES (?1, ?2)",
            params![id, name],
        )?;
        Ok(())
    }

    /// List people alphabetically with counts of linked recordings.
    pub fn list_library_speakers(&self) -> Result<Vec<LibrarySpeaker>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT l.id, l.name, COUNT(DISTINCT m.recording_id)
               FROM speaker_library l
               LEFT JOIN speaker_matches m ON m.library_id = l.id
              GROUP BY l.id, l.name
              ORDER BY l.name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(LibrarySpeaker {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    identified_count: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Rename a person.
    pub fn rename_library_speaker(&self, id: &str, name: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE speaker_library SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    /// Delete a person and cascade to matches.
    pub fn delete_library_speaker(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM speaker_library WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Link a recording speaker to a library entry.
    pub fn link_speaker(
        &self,
        recording_id: &str,
        speaker_id: &str,
        library_id: &str,
        confidence: f64,
    ) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT OR REPLACE INTO speaker_matches
               (recording_id, speaker_id, library_id, confidence)
             VALUES (?1, ?2, ?3, ?4)",
            params![recording_id, speaker_id, library_id, confidence],
        )?;
        Ok(())
    }

    /// Rejecting a suggestion (Issue #227, ADR-0058) unlinks the speaker, clears the name and
    /// records that the person is absent so automatic naming after a redo does not
    /// name anyone in it after them again. One transaction. No link = only the name is cleared.
    pub fn reject_speaker_match(&self, recording_id: &str, speaker_id: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let library_id: Option<String> = tx
            .query_row(
                "SELECT library_id FROM speaker_matches WHERE recording_id = ?1 AND speaker_id = ?2",
                params![recording_id, speaker_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(library_id) = &library_id {
            tx.execute(
                "INSERT OR IGNORE INTO speaker_rejections (recording_id, library_id) VALUES (?1, ?2)",
                params![recording_id, library_id],
            )?;
        }
        tx.execute(
            "DELETE FROM speaker_matches WHERE recording_id = ?1 AND speaker_id = ?2",
            params![recording_id, speaker_id],
        )?;
        set_name(&tx, recording_id, speaker_id, None)?;
        tx.commit()?;
        Ok(())
    }

    /// Unlink a recording speaker.
    pub fn unlink_speaker(&self, recording_id: &str, speaker_id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM speaker_matches WHERE recording_id = ?1 AND speaker_id = ?2",
            params![recording_id, speaker_id],
        )?;
        Ok(())
    }

    /// Name the speakers of a recording who clearly match a person in the speaker library
    /// (Issue #227, ADR-0058): link them and set that person's name as the display name, in
    /// one transaction. Speakers the user already named or linked, the meeting's own mic
    /// speaker, and speakers below the enrol gate are left alone. Returns who was named.
    ///
    /// When the recording has a list of participants, a voice without a name is named only after
    /// a person on it (#545) or after the user, whom a list from the guests of a calendar event
    /// leaves out. Any other match stays a suggestion.
    ///
    /// Reject the match on the speaker chip to unlink it and clear the name.
    pub fn auto_name_speakers(&self, recording_id: &str) -> Result<Vec<AutoNamedSpeaker>> {
        let suggestions = self.identify_speakers(recording_id)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let names: HashMap<String, Option<String>> = {
            let mut stmt = tx
                .prepare("SELECT speaker_id, display_name FROM speakers WHERE recording_id = ?1")?;
            let rows = stmt
                .query_map(params![recording_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows.into_iter().collect()
        };
        let rejected: std::collections::HashSet<String> = {
            let mut stmt =
                tx.prepare("SELECT library_id FROM speaker_rejections WHERE recording_id = ?1")?;
            let rows = stmt
                .query_map(params![recording_id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows.into_iter().collect()
        };
        let mut listed: std::collections::HashSet<String> = read_participants(&tx, recording_id)?
            .iter()
            .map(|name| person_key(name))
            .collect();
        if !listed.is_empty() {
            // The user is there too: whoever the voice of their own microphone is named after, in this
            // recording or else in the latest one. It has no voiceprint, so there is no link.
            let own: Option<String> = tx
                .query_row(
                    "SELECT s.display_name FROM speakers s JOIN recordings r ON r.id = s.recording_id
                     WHERE s.speaker_id = ?1 AND s.display_name IS NOT NULL
                     ORDER BY r.id = ?2 DESC, r.created_at DESC LIMIT 1",
                    params![crate::merge::SELF_SPEAKER_ID, recording_id],
                    |r| r.get(0),
                )
                .optional()?;
            listed.extend(own.map(|name| person_key(&name)));
        }
        let mut picks = pick_auto_names(&suggestions, |sid| names.get(sid).cloned(), &rejected);
        // Only after the picking, so that two voices matching one person still rule each other
        // out. A picked voice that has a name carries that person's own name: it is linked again.
        picks.retain(|pick| {
            let has_name = matches!(names.get(&pick.speaker_id), Some(Some(_)));
            listed.is_empty() || has_name || listed.contains(&person_key(&pick.name))
        });
        let mut applied = Vec::with_capacity(picks.len());
        for pick in picks {
            // `identify_speakers` read the links before this transaction. If the user linked
            // the speaker in the meantime, theirs wins: insert only when there is still no link.
            let inserted = tx.execute(
                "INSERT INTO speaker_matches (recording_id, speaker_id, library_id, confidence)
                 SELECT ?1, ?2, ?3, ?4
                 WHERE NOT EXISTS (
                   SELECT 1 FROM speaker_matches WHERE recording_id = ?1 AND speaker_id = ?2
                 )",
                params![
                    recording_id,
                    pick.speaker_id,
                    pick.library_id,
                    pick.confidence
                ],
            )?;
            if inserted == 0 {
                continue;
            }
            tx.execute(
                "UPDATE speakers SET display_name = ?3
                 WHERE recording_id = ?1 AND speaker_id = ?2 AND display_name IS NULL",
                params![recording_id, pick.speaker_id, pick.name],
            )?;
            applied.push(pick);
        }
        tx.commit()?;
        Ok(applied)
    }

    /// Compare each speaker against library centroids (ADR-0018). Average and normalize linked
    /// voiceprints, excluding this recording
    ///   to avoid matching a recording to itself.
    /// Flag speakers below the minimum enrollment duration.
    /// See [`SqliteStore::auto_name_speakers`] (ADR-0058).
    pub fn identify_speakers(&self, recording_id: &str) -> Result<Vec<SpeakerMatchSuggestion>> {
        let conn = self.conn();

        // Read IDs, vectors and durations from this recording.
        let rec_speakers: Vec<(String, Vec<f32>, i64)> = {
            let mut stmt = conn.prepare(
                "SELECT speaker_id, vector, duration_ms FROM speaker_embeddings
                 WHERE recording_id = ?1 ORDER BY speaker_id ASC",
            )?;
            let rows = stmt
                .query_map(params![recording_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        blob_to_f32(&r.get::<_, Vec<u8>>(1)?),
                        r.get::<_, i64>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };

        // Read confirmed speaker-to-person links.
        let linked: HashMap<String, String> = {
            let mut stmt = conn.prepare(
                "SELECT speaker_id, library_id FROM speaker_matches WHERE recording_id = ?1",
            )?;
            let rows = stmt
                .query_map(params![recording_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows.into_iter().collect()
        };

        // Group linked voiceprints by person, excluding the current recording.
        let mut lib_vecs: HashMap<String, (String, Vec<Vec<f32>>)> = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT m.library_id, l.name, e.vector
                   FROM speaker_matches m
                   JOIN speaker_library l ON l.id = m.library_id
                   JOIN speaker_embeddings e
                     ON e.recording_id = m.recording_id AND e.speaker_id = m.speaker_id
                  WHERE m.recording_id <> ?1",
            )?;
            let rows = stmt.query_map(params![recording_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    blob_to_f32(&r.get::<_, Vec<u8>>(2)?),
                ))
            })?;
            for row in rows {
                let (lib_id, name, vec) = row?;
                lib_vecs
                    .entry(lib_id)
                    .or_insert_with(|| (name, Vec::new()))
                    .1
                    .push(vec);
            }
        }
        // Average then normalize each person's centroid.
        let library: Vec<(String, String, Vec<f32>)> = lib_vecs
            .into_iter()
            .map(|(id, (name, vecs))| (id, name, l2_mean(&vecs)))
            .collect();

        let mut out = Vec::with_capacity(rec_speakers.len());
        for (sid, vec, dur) in rec_speakers {
            let linked_library_id = linked.get(&sid).cloned();
            if (dur as u64) < MIN_ENROLL_MS {
                out.push(SpeakerMatchSuggestion {
                    speaker_id: sid,
                    linked_library_id,
                    top_library_id: None,
                    top_name: None,
                    confidence: None,
                    margin: None,
                    below_enroll_gate: true,
                });
                continue;
            }
            // Rank normalized vectors by cosine.
            let mut scored: Vec<(f64, &str, &str)> = library
                .iter()
                .filter(|(_, _, c)| c.len() == vec.len()) // Skip incompatible dimensions from other models
                .map(|(id, name, c)| (dot(&vec, c) as f64, id.as_str(), name.as_str()))
                .collect();
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
            let (top_library_id, top_name, confidence, margin) = match scored.first() {
                Some(&(s1, id, name)) => (
                    Some(id.to_string()),
                    Some(name.to_string()),
                    Some(s1),
                    scored.get(1).map(|&(s2, ..)| s1 - s2),
                ),
                None => (None, None, None, None),
            };
            out.push(SpeakerMatchSuggestion {
                speaker_id: sid,
                linked_library_id,
                top_library_id,
                top_name,
                confidence,
                margin,
                below_enroll_gate: false,
            });
        }
        Ok(out)
    }
}

/// Which suggestions are safe to apply without asking (ADR-0058). `display_name(speaker_id)`
/// gives the speaker's current name (`None` = no such speaker row, `Some(None)` = unnamed).
///
/// A speaker that already carries the matched person's own name is linked again: a redo of
/// speaker separation carries names forward but drops library links, and the link is what
/// keeps the voice in that person's voiceprint and offers to reject the match. Any other name
/// is the user's and is left alone.
///
/// Never pick people whose matches the user rejected for this recording.
///
/// A person already linked to another speaker of this recording is not used again, and when
/// two speakers clear the bar for the same person, neither is named: one person is one voice,
/// so one of the two matches is wrong and the voiceprints cannot say which.
pub(crate) fn pick_auto_names(
    suggestions: &[SpeakerMatchSuggestion],
    display_name: impl Fn(&str) -> Option<Option<String>>,
    rejected: &std::collections::HashSet<String>,
) -> Vec<AutoNamedSpeaker> {
    let taken: std::collections::HashSet<&str> = suggestions
        .iter()
        .filter_map(|s| s.linked_library_id.as_deref())
        .collect();
    let candidates: Vec<AutoNamedSpeaker> = suggestions
        .iter()
        .filter(|s| s.speaker_id != crate::merge::SELF_SPEAKER_ID)
        .filter(|s| s.linked_library_id.is_none() && !s.below_enroll_gate)
        .filter_map(|s| {
            let current = display_name(&s.speaker_id)?;
            if current.is_some() && current != s.top_name {
                return None;
            }
            let confidence = s.confidence?;
            let clear = confidence >= AUTO_NAME_MIN_COSINE
                && s.margin.is_none_or(|m| m >= AUTO_NAME_MIN_MARGIN);
            let library_id = s.top_library_id.as_deref()?;
            let name = s.top_name.clone()?;
            (clear && !taken.contains(library_id) && !rejected.contains(library_id)).then(|| {
                AutoNamedSpeaker {
                    speaker_id: s.speaker_id.clone(),
                    library_id: library_id.to_string(),
                    name,
                    confidence,
                }
            })
        })
        .collect();
    candidates
        .iter()
        .filter(|c| {
            candidates
                .iter()
                .filter(|o| o.library_id == c.library_id)
                .count()
                == 1
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{rec, transcript};
    use super::*;

    /// The text, the to-do and the owner of the newest minutes, and whether they are out of date.
    fn minutes(s: &SqliteStore) -> (String, String, Option<String>, bool) {
        let mut detail = s.get_recording_detail("r1").unwrap().unwrap();
        let mut summary = detail.summaries.remove(0);
        let item = summary.action_items.remove(0);
        (summary.content, item.text, item.assignee, summary.stale)
    }

    #[test]
    fn a_first_name_goes_into_the_saved_minutes_and_a_changed_one_marks_them_out_of_date() {
        let s = SqliteStore::open_in_memory().unwrap();
        let speaker = Speaker {
            id: "S2".into(),
            label: "相手2".into(),
            display_name: None,
        };
        s.save_recording(&rec("r1"), &transcript(), &[speaker])
            .unwrap();
        let saved = Summary {
            template_id: "minutes".into(),
            content: "- 話者2に資料を送る (担当: 話者1)".into(),
            action_items: vec![ActionItem {
                text: "話者2に資料を送る".into(),
                assignee: Some("話者2".into()),
                due: None,
                done: false,
            }],
            stale: false,
        };
        s.save_summary("r1", &saved).unwrap();

        s.rename_speaker("r1", "S2", Some("田中 美咲")).unwrap();
        let named = (
            "- 田中 美咲に資料を送る (担当: 話者1)".to_string(),
            "田中 美咲に資料を送る".to_string(),
            Some("田中 美咲".to_string()),
        );
        let (content, text, owner, stale) = minutes(&s);
        assert_eq!((content, text, owner), named);
        assert!(!stale);
        // The same name again changes nothing.
        s.rename_speaker("r1", "S2", Some("田中 美咲")).unwrap();
        assert!(!minutes(&s).3);

        // "Not this person" and another name: the text stays, and the user is told.
        s.reject_speaker_match("r1", "S2").unwrap();
        let (content, text, owner, stale) = minutes(&s);
        assert_eq!((content, text, owner), named);
        assert!(stale);
    }

    #[test]
    fn a_name_with_its_own_label_in_it_is_no_label_that_is_left() {
        let s = SqliteStore::open_in_memory().unwrap();
        let speaker = Speaker {
            id: "S2".into(),
            label: "相手2".into(),
            display_name: None,
        };
        s.save_recording(&rec("r1"), &transcript(), &[speaker])
            .unwrap();
        s.save_summary("r1", &made("- 送る (担当: 相手2)", "相手2"))
            .unwrap();
        s.rename_speaker("r1", "S2", Some("相手2（営業）")).unwrap();
        let (content, _, owner, stale) = minutes(&s);
        assert_eq!(content, "- 送る (担当: 相手2（営業）)");
        assert_eq!((owner.as_deref(), stale), (Some("相手2（営業）"), false));

        // Cleared and given again, the name is not put into itself.
        s.rename_speaker("r1", "S2", None).unwrap();
        s.rename_speaker("r1", "S2", Some("相手2（営業）")).unwrap();
        let (content, _, owner, _) = minutes(&s);
        assert_eq!(content, "- 送る (担当: 相手2（営業）)");
        assert_eq!(owner.as_deref(), Some("相手2（営業）"));
    }

    fn save_minutes(s: &SqliteStore, id: &str, content: &str, owner: &str) {
        let speaker = Speaker {
            id: id.into(),
            label: id.into(),
            display_name: None,
        };
        s.save_recording(&rec("r1"), &transcript(), &[speaker])
            .unwrap();
        s.save_summary("r1", &made(content, owner)).unwrap();
    }

    fn made(content: &str, owner: &str) -> Summary {
        Summary {
            template_id: "minutes".into(),
            content: content.into(),
            action_items: vec![ActionItem {
                text: "送る".into(),
                assignee: Some(owner.into()),
                due: None,
                done: false,
            }],
            stale: false,
        }
    }

    #[test]
    fn the_users_name_goes_to_their_to_dos_and_other_labels_are_told() {
        for (content, stale) in [
            ("- 送る (担当: 自分)", false),
            ("自分が話す\n- 送る (担当: 自分)", true),
        ] {
            let s = SqliteStore::open_in_memory().unwrap();
            save_minutes(&s, "self", content, "自分");
            s.rename_speaker("r1", "self", Some("佐藤")).unwrap();
            let now = minutes(&s);
            assert!(now.0.ends_with("(担当: 佐藤)"));
            assert_eq!((now.2.as_deref(), now.3), (Some("佐藤"), stale));
        }
    }

    #[test]
    fn one_person_split_into_two_speakers_becomes_one_owner() {
        let s = SqliteStore::open_in_memory().unwrap();
        let speaker = |id: &str| Speaker {
            id: id.into(),
            label: id.into(),
            display_name: None,
        };
        s.save_recording(&rec("r1"), &transcript(), &[speaker("S2"), speaker("S3")])
            .unwrap();
        s.save_summary("r1", &made("- 送る（担当: 話者 2,3）", "話者 2,3"))
            .unwrap();
        s.rename_speaker("r1", "S2", Some("田中")).unwrap();
        let now = minutes(&s);
        assert_eq!((now.2.as_deref(), now.3), (Some("話者 2,3"), true));
        s.rename_speaker("r1", "S3", Some("田中")).unwrap();
        let now = minutes(&s);
        assert_eq!(now.0, "- 送る（担当: 田中）");
        assert_eq!(
            (now.2.as_deref(), now.3),
            (Some("田中"), false),
            "no notice"
        );
    }

    #[test]
    fn a_label_that_goes_leaves_other_reasons_for_the_notice() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_minutes(&s, "S2", "話者2が送る", "話者2");
        assert!(s.update_segment_text("r1", 0, "直した行").unwrap());
        s.rename_speaker("r1", "S2", Some("田中")).unwrap();
        assert!(minutes(&s).3);
    }

    #[test]
    fn migration_from_v16_keeps_names_that_look_like_labels() {
        for (id, name, label) in [
            ("S2", "不明", "話者2"),
            ("self", "自分（佐藤）", "自分（佐藤）"),
        ] {
            let s = SqliteStore::open_in_memory().unwrap();
            let text = format!("# やること\n- 送る（担当: {label}）");
            save_minutes(&s, id, &text, label);
            let conn = s.conn();
            conn.execute("UPDATE speakers SET display_name = ?1", [name])
                .unwrap();
            conn.pragma_update(None, "user_version", 16).unwrap();
            migrate(&conn).unwrap();
            drop(conn);
            let now = minutes(&s);
            assert_eq!(now.0, format!("# やること\n- 送る（担当: {name}）"));
            assert_eq!(now.2.as_deref(), Some(name));
        }
    }

    #[test]
    fn migration_from_v16_brings_old_minutes_in_line() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_minutes(
            &s,
            "S2",
            "# やること\n- 送る（担当: 話者 2、期限: 未定）",
            "話者 2",
        );
        let again = |version: i64| {
            let conn = s.conn();
            conn.pragma_update(None, "user_version", version).unwrap();
            migrate(&conn).unwrap();
        };
        let set = |sql: &str| s.conn().execute_batch(sql).unwrap();
        set("UPDATE speakers SET display_name = '田中';
             UPDATE action_items SET due = '未定', done_at = '2026-12-20T00:00:00Z'");
        again(17);
        assert_eq!(minutes(&s).2.as_deref(), Some("話者 2"), "only once");

        again(16);
        let now = minutes(&s);
        assert_eq!(now.0, "# やること\n- 送る（担当: 田中）");
        assert_eq!((now.2.as_deref(), now.3), (Some("田中"), false));
        let item =
            s.get_recording_detail("r1").unwrap().unwrap().summaries[0].action_items[0].clone();
        assert_eq!((item.due, item.done), (None, true));

        // The numbers of minutes from before a new speaker separation can mean other people.
        set("UPDATE summaries SET content = '話者2の案', stale = 1;
             UPDATE action_items SET assignee = '不明', due = '金曜'");
        again(16);
        let now = minutes(&s);
        assert_eq!((now.0.as_str(), now.2, now.3), ("話者2の案", None, true));
        let item =
            s.get_recording_detail("r1").unwrap().unwrap().summaries[0].action_items[0].clone();
        assert_eq!(item.due.as_deref(), Some("金曜"));
    }

    #[test]
    fn an_edited_line_does_not_keep_a_first_name_out() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_minutes(&s, "S2", "話者2が送る", "話者2");
        assert!(s.update_segment_text("r1", 0, "直した行").unwrap());
        s.rename_speaker("r1", "S2", Some("田中")).unwrap();
        let now = minutes(&s);
        assert_eq!((now.0.as_str(), now.3), ("田中が送る", true));
    }

    #[test]
    fn a_name_does_not_go_to_an_earlier_speaker_with_the_same_number() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_minutes(&s, "S1", "", "話者1");
        let add = || s.set_segment_new_speaker("r1", 0, crate::lang::Lang::Ja);
        let first = add().unwrap().id;
        s.save_summary("r1", &made("話者2が送る", "話者2")).unwrap();
        s.set_segment_speaker("r1", 0, Some("S1")).unwrap();
        assert_eq!(add().unwrap().id, first);
        s.rename_speaker("r1", &first, Some("田中")).unwrap();
        let now = minutes(&s);
        assert_eq!((now.0.as_str(), now.3), ("話者2が送る", true));
    }

    #[test]
    fn a_name_given_while_the_minutes_are_made_counts() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_minutes(&s, "S2", "", "話者2");
        let read = || s.get_recording_detail("r1").unwrap().unwrap();
        let save = |content: &str, before: &RecordingDetail| {
            let lines = &before.transcript;
            s.save_summary_for_transcript("r1", &made(content, "x"), lines, &before.speakers)
                .unwrap()
                .1
        };
        let nameless = read();
        s.rename_speaker("r1", "S2", Some("田中")).unwrap();
        let saved = save("話者2が送る", &nameless);
        assert_eq!((saved.content.as_str(), saved.stale), ("田中が送る", false));

        let named = read();
        s.rename_speaker("r1", "S2", Some("鈴木")).unwrap();
        let saved = save("田中が送る", &named);
        assert_eq!((saved.content.as_str(), saved.stale), ("田中が送る", true));
        assert!(!save("鈴木が送る", &read()).stale);
    }

    #[test]
    fn minutes_from_before_a_new_separation_keep_their_labels() {
        let s = SqliteStore::open_in_memory().unwrap();
        let speaker = Speaker {
            id: "S2".into(),
            label: "話者2".into(),
            display_name: None,
        };
        s.save_recording(&rec("r1"), &transcript(), &[speaker])
            .unwrap();
        let old = Summary {
            template_id: "minutes".into(),
            content: "話者2".into(),
            action_items: vec![],
            stale: false,
        };
        s.save_summary("r1", &old).unwrap();
        s.conn()
            .execute("UPDATE summaries SET stale = 1", [])
            .unwrap();
        s.rename_speaker("r1", "S2", Some("田中")).unwrap();
        let detail = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(detail.summaries[0].content, "話者2");
    }

    fn sug(id: &str, person: &str, conf: f64, margin: Option<f64>) -> SpeakerMatchSuggestion {
        SpeakerMatchSuggestion {
            speaker_id: id.into(),
            linked_library_id: None,
            top_library_id: Some(person.into()),
            top_name: Some(format!("{person} name")),
            confidence: Some(conf),
            margin,
            below_enroll_gate: false,
        }
    }

    fn ids(picks: &[AutoNamedSpeaker]) -> Vec<&str> {
        picks.iter().map(|p| p.speaker_id.as_str()).collect()
    }

    #[test]
    fn pick_needs_cosine_and_margin() {
        let list = vec![
            sug("S1", "P1", 0.80, Some(0.40)),
            sug("S2", "P2", 0.74, Some(0.40)),
            sug("S3", "P3", 0.90, Some(0.10)),
            // A library with one person has no runner-up, so there is no margin to check.
            sug("S4", "P4", 0.76, None),
        ];
        assert_eq!(
            ids(&pick_auto_names(&list, |_| Some(None), &Default::default())),
            ["S1", "S4"]
        );
    }

    #[test]
    fn pick_skips_named_linked_gated_and_self() {
        let mut linked = sug("S2", "P2", 0.9, Some(0.5));
        linked.linked_library_id = Some("P2".into());
        let mut gated = sug("S3", "P3", 0.9, Some(0.5));
        gated.below_enroll_gate = true;
        let list = vec![
            sug("S1", "P1", 0.9, Some(0.5)),
            linked,
            gated,
            sug(crate::merge::SELF_SPEAKER_ID, "P5", 0.9, Some(0.5)),
            sug("S6", "P6", 0.9, Some(0.5)),
            sug("S7", "P7", 0.9, Some(0.5)),
        ];
        let named = |id: &str| match id {
            "S6" => Some(Some("Someone else".to_string())),
            "S7" => None,
            _ => Some(None),
        };
        assert_eq!(
            ids(&pick_auto_names(&list, named, &Default::default())),
            ["S1"]
        );
    }

    #[test]
    fn pick_relinks_a_speaker_carrying_the_persons_own_name() {
        // A redo preserved "P1 name" but dropped the link.
        let list = vec![
            sug("S1", "P1", 0.9, Some(0.5)),
            sug("S2", "P2", 0.9, Some(0.5)),
        ];
        let named = |id: &str| match id {
            "S1" => Some(Some("P1 name".to_string())),
            _ => Some(Some("Renamed by the user".to_string())),
        };
        assert_eq!(
            ids(&pick_auto_names(&list, named, &Default::default())),
            ["S1"]
        );
    }

    #[test]
    fn pick_uses_each_person_once() {
        let mut linked = sug("S1", "P1", 0.9, Some(0.5));
        linked.linked_library_id = Some("P1".into());
        let list = vec![
            linked,
            // P1 already has a speaker in this recording.
            sug("S2", "P1", 0.95, Some(0.5)),
            // Two speakers both look like P3: neither is named.
            sug("S3", "P3", 0.9, Some(0.5)),
            sug("S4", "P3", 0.8, Some(0.5)),
            sug("S5", "P5", 0.9, Some(0.5)),
        ];
        assert_eq!(
            ids(&pick_auto_names(&list, |_| Some(None), &Default::default())),
            ["S5"]
        );
    }

    /// Recording A links S1 to Alice and S2 to Bob. Recording B has the given voices and list.
    fn store_with_list(voices: [[f32; 2]; 2], list: &[&str]) -> SqliteStore {
        let s = SqliteStore::open_in_memory().unwrap();
        let speakers = ["S1", "S2"].map(|id| Speaker {
            id: id.into(),
            label: id.into(),
            display_name: None,
        });
        for (id, vectors) in [("A", BOTH), ("B", voices)] {
            let rec = Recording {
                id: id.into(),
                source_type: SourceType::Mic,
                title: None,
                duration_ms: 0,
                sample_rate: 16000,
                created_at: "2026-12-27T00:00:00Z".into(),
            };
            let transcript = Transcript {
                language: Some("ja".into()),
                segments: vec![],
            };
            s.save_recording(&rec, &transcript, &speakers).unwrap();
            let embeddings = [("S1", vectors[0]), ("S2", vectors[1])].map(|(speaker, vector)| {
                crate::diarization::SpeakerEmbedding {
                    speaker_id: speaker.into(),
                    vector: vector.to_vec(),
                    duration_ms: 60_000,
                }
            });
            s.save_speaker_embeddings(id, &embeddings, "titanet")
                .unwrap();
        }
        for (person, name, speaker) in [("P1", "Alice", "S1"), ("P2", "Bob", "S2")] {
            s.add_library_speaker(person, name).unwrap();
            s.link_speaker("A", speaker, person, 1.0).unwrap();
        }
        let list: Vec<String> = list.iter().map(|name| name.to_string()).collect();
        s.set_participants("B", &list).unwrap();
        s
    }

    /// S1 is Alice's voice and S2 is Bob's.
    const BOTH: [[f32; 2]; 2] = [[1.0, 0.0], [0.0, 1.0]];

    #[test]
    fn auto_name_uses_only_people_on_the_list() {
        let s = store_with_list(BOTH, &[]);
        assert_eq!(ids(&s.auto_name_speakers("B").unwrap()), ["S1", "S2"]);

        // Full-width letters are the same name. Carol matches no voice and becomes no speaker.
        let s = store_with_list(BOTH, &["Ａｌｉｃｅ", "Carol"]);
        assert_eq!(ids(&s.auto_name_speakers("B").unwrap()), ["S1"]);
        let detail = s.get_recording_detail("B").unwrap().unwrap();
        let shown: Vec<_> = detail
            .speakers
            .iter()
            .map(|speaker| speaker.display_name.as_deref())
            .collect();
        assert_eq!(shown, [Some("Alice"), None]);
        // Bob is still offered.
        let suggestions = s.identify_speakers("B").unwrap();
        assert_eq!(suggestions[1].top_name.as_deref(), Some("Bob"));
        assert_eq!(suggestions[1].linked_library_id, None);
    }

    #[test]
    fn auto_name_finds_a_listed_name_with_a_space_in_it() {
        let s = store_with_list(BOTH, &["佐藤 花子"]);
        s.rename_library_speaker("P2", "佐藤花子").unwrap();
        assert_eq!(ids(&s.auto_name_speakers("B").unwrap()), ["S2"]);
    }

    #[test]
    fn auto_name_uses_the_user_without_an_entry_on_the_list() {
        let s = store_with_list(BOTH, &["Alice"]);
        // In another meeting, the user typed their name for the voice of their microphone.
        let mut online = s.get_recording_detail("A").unwrap().unwrap().recording;
        online.id = "C".into();
        let me = Speaker {
            id: crate::merge::SELF_SPEAKER_ID.into(),
            label: "You".into(),
            display_name: None,
        };
        let transcript = Transcript {
            language: None,
            segments: vec![],
        };
        s.save_recording(&online, &transcript, &[me]).unwrap();
        assert_eq!(ids(&s.auto_name_speakers("B").unwrap()), ["S1"]);
        s.rename_speaker("C", crate::merge::SELF_SPEAKER_ID, Some("Bob"))
            .unwrap();
        assert_eq!(ids(&s.auto_name_speakers("B").unwrap()), ["S2"]);
    }

    #[test]
    fn auto_name_relinks_a_carried_name_that_is_not_on_the_list() {
        let s = store_with_list(BOTH, &["Alice"]);
        s.rename_speaker("B", "S2", Some("Bob")).unwrap();
        assert_eq!(ids(&s.auto_name_speakers("B").unwrap()), ["S1", "S2"]);
    }

    #[test]
    fn auto_name_leaves_two_voices_of_one_person_with_a_list() {
        let alice_twice = [[1.0, 0.0], [1.0, 0.0]];
        let s = store_with_list(alice_twice, &["Alice"]);
        assert!(s.auto_name_speakers("B").unwrap().is_empty());
        // Also when one of them carries her name and she is not on the list.
        let s = store_with_list(alice_twice, &["Bob"]);
        s.rename_speaker("B", "S1", Some("Alice")).unwrap();
        assert!(s.auto_name_speakers("B").unwrap().is_empty());
    }
}
