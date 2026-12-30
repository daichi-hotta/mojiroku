//! Recording storage, listing, detail, edits and deletion.
use super::*;
use crate::summarize::minutes::{has_todo_section, parse_action_items};
use crate::summarize::{names::text_with_labels, owners::Owners};

/// Insert segments in index order.
fn insert_segments(
    tx: &rusqlite::Transaction<'_>,
    recording_id: &str,
    transcript: &Transcript,
) -> Result<()> {
    let mut stmt = tx.prepare(
        "INSERT INTO segments (recording_id, idx, start_ms, end_ms, text, speaker_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (i, seg) in transcript.segments.iter().enumerate() {
        stmt.execute(params![
            recording_id,
            i as i64,
            seg.start_ms as i64,
            seg.end_ms as i64,
            seg.text,
            seg.speaker_id,
        ])?;
    }
    Ok(())
}

/// Mark the summaries of a recording out of date after an edit of a line. `stale` is 1 when the speakers
/// may have been numbered anew since, so that a label in the text can mean somebody else, and 2 when
/// the numbers still mean the same people. A new name goes only into the latter (ADR-0082).
pub(super) const MARK_EDITED: &str =
    "UPDATE summaries SET stale = CASE stale WHEN 1 THEN 1 ELSE 2 END WHERE recording_id = ?1";

/// Whether `new` can be `old` with a word corrected: all but a quarter of the longer one is the start
/// and the end that they share.
fn is_correction(old: &str, new: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let ends = a[start..].iter().rev().zip(b[start..].iter().rev());
    let end = ends.take_while(|(x, y)| x == y).count();
    let longer = a.len().max(b.len());
    (longer - start - end) * 4 <= longer
}

/// The `done_at` of each to-do after an edit by hand (Issue #590). An unchanged to-do keeps its own. A
/// changed one takes it from the only to-do before that it can come from, when it is also the only one
/// that can come from there. Any other stays open: a finished one that comes back is better than an open
/// one that is lost.
fn ticks_after_edit(
    old: &[(ActionItem, Option<String>)],
    new: &[ActionItem],
) -> Vec<Option<String>> {
    let rules: [fn(&ActionItem, &ActionItem) -> bool; 4] = [
        |a, b| (&a.text, &a.assignee, &a.due) == (&b.text, &b.assignee, &b.due),
        |a, b| (&a.text, &a.assignee) == (&b.text, &b.assignee),
        |a, b| a.text == b.text,
        |a, b| a.assignee == b.assignee && is_correction(&a.text, &b.text),
    ];
    let mut pairs: Vec<Option<usize>> = vec![None; new.len()];
    for (r, same) in rules.iter().enumerate() {
        let before = pairs.clone();
        let olds_of = |j: usize| -> Vec<usize> {
            let free = (0..old.len()).filter(|i| !before.contains(&Some(*i)));
            free.filter(|i| same(&old[*i].0, &new[j])).collect()
        };
        let news_of = |i: usize| -> Vec<usize> {
            let free = (0..new.len()).filter(|j| before[*j].is_none());
            free.filter(|j| same(&old[i].0, &new[*j])).collect()
        };
        for j in (0..new.len()).filter(|j| before[*j].is_none()) {
            let olds = olds_of(j);
            let Some(news) = olds.first().map(|i| news_of(*i)) else {
                continue;
            };
            // Copies of one to-do are paired in order, unless an open one may be the one that is left.
            let copies =
                r == 0 && (olds.len() <= news.len() || olds.iter().all(|i| old[*i].1.is_some()));
            if copies || (olds.len() == 1 && news.len() == 1) {
                let nth = news.iter().position(|n| *n == j);
                pairs[j] = nth.and_then(|n| olds.get(n)).copied();
            }
        }
    }
    pairs.iter().map(|p| old[(*p)?].1.clone()).collect()
}

/// Insert a summary and its action items and return its row ID. `stale` is the number to store: see
/// [`MARK_EDITED`]. `edited` says that the user corrected the version before by hand.
fn insert_summary(
    tx: &rusqlite::Transaction<'_>,
    recording_id: &str,
    summary: &Summary,
    stale: i64,
    edited: bool,
) -> Result<i64> {
    // A to-do takes the done_at of the version before's to-do with exactly its text, paired
    // one to one in order, so one finished copy never finishes two (Issue #337). An older version
    // can say 「話者2」 where this one has 「相手2」 (Issue #566).
    let speakers = super::speaker::read_speakers(tx, recording_id)?;
    let newest = newest_summary_id(tx, recording_id, &summary.template_id)?;
    // Made before a passage was removed, so it can hold what the user wants gone (ADR-0095).
    let before_removal = tx
        .query_row(
            "SELECT before_removal FROM summaries WHERE id = ?1",
            params![newest],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    let mut previous: Vec<(ActionItem, Option<String>)> = tx
        .prepare(
            "SELECT text, assignee, due, done_at FROM action_items WHERE summary_id = ?1 ORDER BY idx",
        )?
        .query_map(params![newest], |r| {
            let item = ActionItem {
                text: r.get(0)?,
                assignee: r.get(1)?,
                due: r.get(2)?,
                done: false,
            };
            Ok((item, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let after_edit = edited.then(|| ticks_after_edit(&previous, &summary.action_items));
    // Let the schema supply created_at.
    tx.execute(
        "INSERT INTO summaries (recording_id, template_id, content, stale, before_removal)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            recording_id,
            summary.template_id,
            summary.content,
            stale,
            // A correction by hand can leave the words where they are.
            before_removal && edited
        ],
    )?;
    let summary_id = tx.last_insert_rowid();
    let mut stmt = tx.prepare(
        "INSERT INTO action_items (summary_id, idx, text, assignee, due, done_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (i, item) in summary.action_items.iter().enumerate() {
        let same = |(old, _): &(ActionItem, _)| {
            old.text == item.text || text_with_labels(&old.text, &speakers) == item.text
        };
        let done_at = if let Some(ticks) = &after_edit {
            ticks[i].clone()
        } else {
            let pair = previous.iter().position(same);
            pair.and_then(|p| previous.remove(p).1)
        };
        stmt.execute(params![
            summary_id,
            i as i64,
            item.text,
            item.assignee,
            item.due,
            done_at
        ])?;
    }
    if before_removal {
        tx.execute(
            "DELETE FROM summaries WHERE recording_id = ?1 AND template_id = ?2 AND id <> ?3",
            params![recording_id, summary.template_id, summary_id],
        )?;
        super::passage::owe_tidy_up(tx)?;
    }
    Ok(summary_id)
}

/// The newest saved version of one template, which the detail view shows.
fn newest_summary_id(
    conn: &Connection,
    recording_id: &str,
    template_id: &str,
) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM summaries WHERE recording_id = ?1 AND template_id = ?2
             ORDER BY created_at DESC, id DESC LIMIT 1",
            params![recording_id, template_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// One summary's to-dos in order. `done_at` is v12; a reader of an older DB sees none done.
fn read_action_items(conn: &Connection, summary_id: i64) -> Result<Vec<ActionItem>> {
    let done = if column_exists(conn, "action_items", "done_at")? {
        "done_at IS NOT NULL"
    } else {
        "0"
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT text, assignee, due, {done} FROM action_items
         WHERE summary_id = ?1 ORDER BY idx ASC"
    ))?;
    let items = stmt
        .query_map(params![summary_id], |r| {
            Ok(ActionItem {
                text: r.get(0)?,
                assignee: r.get(1)?,
                due: r.get(2)?,
                done: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(items)
}

/// Replace all speakers. An empty list clears them.
fn replace_speakers_rows(
    tx: &rusqlite::Transaction<'_>,
    recording_id: &str,
    speakers: &[Speaker],
) -> Result<()> {
    tx.execute(
        "DELETE FROM speakers WHERE recording_id = ?1",
        params![recording_id],
    )?;
    let mut stmt = tx.prepare(
        "INSERT INTO speakers (recording_id, speaker_id, label, display_name)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for sp in speakers {
        stmt.execute(params![recording_id, sp.id, sp.label, sp.display_name])?;
    }
    Ok(())
}

/// Recognize numbered speaker and guest labels in either language.
pub(super) fn labels_lang(labels: &[String]) -> Option<crate::lang::Lang> {
    labels.iter().find_map(|l| {
        if ["話者", "相手", "同席者"].iter().any(|w| l.starts_with(w)) {
            Some(crate::lang::Lang::Ja)
        } else if ["Speaker ", "Guest ", "In-room "]
            .iter()
            .any(|w| l.starts_with(w))
        {
            Some(crate::lang::Lang::En)
        } else {
            None
        }
    })
}

/// Create a manual speaker without a voiceprint for splits and preserved corrections (ADR-0060).
/// See set_segment_new_speaker for naming. `in_the_room`: their lines come from the microphone (ADR-0085).
pub(super) fn add_manual_speaker(
    conn: &Connection,
    recording_id: &str,
    display_name: Option<&str>,
    in_the_room: bool,
    lang: crate::lang::Lang,
) -> Result<Speaker> {
    // Check both tables because segments can retain IDs missing from speakers.
    let mut used = std::collections::HashSet::new();
    {
        let mut stmt = conn.prepare(
            "SELECT speaker_id FROM speakers WHERE recording_id = ?1
             UNION
             SELECT speaker_id FROM segments
              WHERE recording_id = ?1 AND speaker_id IS NOT NULL
             UNION
             SELECT speaker_id FROM speaker_embeddings WHERE recording_id = ?1
             UNION
             SELECT speaker_id FROM speaker_matches WHERE recording_id = ?1",
        )?;
        let ids = stmt.query_map(params![recording_id], |r| r.get::<_, String>(0))?;
        for id in ids {
            used.insert(id?);
        }
    }
    // Match the recording's label language, which may differ from current preferences.
    let labels: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT label FROM speakers WHERE recording_id = ?1 AND speaker_id <> ?2")?;
        let rows = stmt.query_map(params![recording_id, crate::merge::SELF_SPEAKER_ID], |r| {
            r.get::<_, String>(0)
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    // The self label also indicates language.
    let self_label: Option<String> = conn
        .query_row(
            "SELECT label FROM speakers WHERE recording_id = ?1 AND speaker_id = ?2",
            params![recording_id, crate::merge::SELF_SPEAKER_ID],
            |r| r.get(0),
        )
        .optional()?;
    let self_lang = match self_label.as_deref() {
        Some("あなた") => Some(crate::lang::Lang::Ja),
        Some("You") => Some(crate::lang::Lang::En),
        _ => None,
    };
    let lang = labels_lang(&labels).or(self_lang).unwrap_or(lang);
    // Two-track meetings use numbered guest labels.
    let meeting = self_label.is_some()
        || labels
            .iter()
            .any(|l| l.starts_with("相手") || l.starts_with("Guest "));
    // Start after the current count. Summary prompts use IDs, so match label and ID numbers. Skip
    // occupied labels and IDs in any of the four tables, including voiceprints and links.
    let mut n = labels.len();
    let speaker = loop {
        let id = format!("S{}", n + 1);
        let base = Speaker {
            id,
            label: crate::lang::default_speaker_label(n + 1, lang),
            display_name: display_name.map(str::to_string),
        };
        let candidate = if in_the_room {
            let label = crate::room::speaker(n + 1, lang).label;
            Speaker { label, ..base }
        } else if meeting {
            crate::merge::guest_speaker(base, n, lang)
        } else {
            base
        };
        if !used.contains(&candidate.id) && !labels.contains(&candidate.label) {
            break candidate;
        }
        n += 1;
    };

    conn.execute(
        "INSERT INTO speakers (recording_id, speaker_id, label, display_name, manual)
         VALUES (?1, ?2, ?3, ?4, 1)",
        params![
            recording_id,
            speaker.id,
            speaker.label,
            speaker.display_name
        ],
    )?;
    Ok(speaker)
}

/// Check for queued or running jobs, excluding titles.
pub(super) fn refuse_while_busy(conn: &Connection, recording_id: &str) -> Result<()> {
    if super::job::active_job_row(conn, recording_id)?.is_some() {
        return Err(crate::error::CoreError::Db(
            "error.segment.busy".to_string(),
        ));
    }
    Ok(())
}

/// Let the search find the lines as they are now, joined in order as in `replace_transcript`.
pub(super) fn index_lines(conn: &Connection, recording_id: &str) -> Result<()> {
    let mut stmt =
        conn.prepare("SELECT text FROM segments WHERE recording_id = ?1 ORDER BY idx")?;
    let texts = stmt
        .query_map(params![recording_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    conn.execute(
        "UPDATE rec_fts SET body = ?2 WHERE recording_id = ?1",
        params![recording_id, texts.join("\n")],
    )?;
    Ok(())
}

/// The text of a corrected line as it is saved: trimmed, with a space for line breaks.
fn clean_line(text: &str) -> String {
    text.split(|c: char| {
        matches!(
            c,
            '\r' | '\n' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
    })
    .map(str::trim)
    .filter(|l| !l.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

/// One line for update_segment_texts: `after` replaces the text `before`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SegmentTextEdit {
    pub idx: u32,
    pub before: String,
    pub after: String,
}

/// Result of set_segment_speaker, including whether anything changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SegmentSpeakerChange {
    pub changed: bool,
    pub removed_speaker_id: Option<String>,
}

fn set_title(conn: &Connection, recording_id: &str, title: Option<&str>) -> Result<()> {
    let title = title.map(str::trim).filter(|s| !s.is_empty());
    conn.execute(
        "UPDATE recordings SET title = ?2 WHERE id = ?1",
        params![recording_id, title],
    )?;
    conn.execute(
        "UPDATE rec_fts SET title = ?2 WHERE recording_id = ?1",
        params![recording_id, title.unwrap_or("")],
    )?;
    Ok(())
}

impl SqliteStore {
    /// Save the recording and transcription results together.
    pub fn save_recording(
        &self,
        rec: &Recording,
        transcript: &Transcript,
        speakers: &[Speaker],
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO recordings
               (id, source_type, title, duration_ms, sample_rate, language, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                rec.id,
                source_type_str(rec.source_type),
                rec.title,
                rec.duration_ms as i64,
                rec.sample_rate as i64,
                transcript.language,
                rec.created_at,
            ],
        )?;
        insert_segments(&tx, &rec.id, transcript)?;
        replace_speakers_rows(&tx, &rec.id, speakers)?;
        // Keep one FTS row per recording with title and segment text.
        let body = transcript
            .segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        tx.execute(
            "INSERT INTO rec_fts (title, body, recording_id) VALUES (?1, ?2, ?3)",
            params![rec.title.as_deref().unwrap_or(""), body, rec.id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Save the recording before transcription (ADR-0024).
    pub fn insert_recording_only(&self, rec: &Recording) -> Result<()> {
        self.insert_recording_with_translations(rec, &[])
    }

    /// Save the recording and its completed live translations atomically before enqueueing STT.
    pub fn insert_recording_with_translations(
        &self,
        rec: &Recording,
        translations: &[SavedLiveTranslation],
    ) -> Result<()> {
        self.insert_recording_with_live_history(rec, translations, &[])
    }

    /// Save a meeting with its live translations and live transcript in one transaction
    /// before enqueueing STT (ADR-0038, ADR-0048). Nothing is saved if any part fails.
    pub fn insert_recording_with_live_history(
        &self,
        rec: &Recording,
        translations: &[SavedLiveTranslation],
        captions: &[SavedLiveCaption],
    ) -> Result<()> {
        validate_live_translations(translations)?;
        validate_live_captions(captions)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO recordings
               (id, source_type, title, duration_ms, sample_rate, language, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
            params![
                rec.id,
                source_type_str(rec.source_type),
                rec.title,
                rec.duration_ms as i64,
                rec.sample_rate as i64,
                rec.created_at,
            ],
        )?;
        tx.execute(
            "INSERT INTO rec_fts (title, body, recording_id) VALUES (?1, '', ?2)",
            params![rec.title.as_deref().unwrap_or(""), rec.id],
        )?;
        translation::insert_rows(&tx, &rec.id, translations)?;
        live_caption::insert_rows(&tx, &rec.id, captions)?;
        tx.commit()?;
        Ok(())
    }

    /// Replace transcript and speakers when transcription completes.
    pub fn replace_transcript(
        &self,
        recording_id: &str,
        transcript: &Transcript,
        speakers: &[Speaker],
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM segments WHERE recording_id = ?1",
            params![recording_id],
        )?;
        insert_segments(&tx, recording_id, transcript)?;
        replace_speakers_rows(&tx, recording_id, speakers)?;
        // Corrections describe the old lines, so drop them with those lines (Issue #332).
        super::correction::clear(&tx, recording_id)?;
        // Translations of texts that the new transcript has once stay (ADR-0062, ADR-0071).
        super::segment_translation::prune(&tx, recording_id, None)?;
        // A new transcription numbers the voices afresh, so old library links and voiceprints
        // would belong to other people (stale links block auto-naming; a stale voiceprint for
        // a reused id, when the new run has none for it, would be matched as if current). The
        // job saves the new voiceprints right after this. Keep the meeting's own mic speaker,
        // as `replace_speaker_assignments` does.
        for table in ["speaker_matches", "speaker_embeddings"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE recording_id = ?1 AND speaker_id <> ?2"),
                params![recording_id, crate::merge::SELF_SPEAKER_ID],
            )?;
        }
        let duration_ms = transcript.segments.last().map(|s| s.end_ms).unwrap_or(0) as i64;
        tx.execute(
            "UPDATE recordings
               SET language = ?2,
                   duration_ms = CASE WHEN duration_ms = 0 THEN ?3 ELSE duration_ms END
             WHERE id = ?1",
            params![recording_id, transcript.language, duration_ms],
        )?;
        let body = transcript
            .segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        tx.execute(
            "UPDATE rec_fts SET body = ?2 WHERE recording_id = ?1",
            params![recording_id, body],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Correct the speaker of one segment (Issue #19).
    ///
    /// Identify a segment by recording_id and idx.
    ///
    /// A supplied speaker must belong to the same recording.
    ///
    /// Keep empty speakers, voiceprints and links for undo. Remove only empty manual speakers
    /// without names, voiceprints or links in this transaction to avoid stranded chips (Issue
    /// #260). Always keep self.
    ///
    /// Invalidate summaries because they may contain speaker names. Leave text unchanged.
    ///
    /// Report only actual changes.
    ///
    /// Reject edits during pending or running transcription or diarization.
    pub fn set_segment_speaker(
        &self,
        recording_id: &str,
        idx: u32,
        speaker_id: Option<&str>,
    ) -> Result<SegmentSpeakerChange> {
        let mut conn = self.conn();
        // Dropping a rusqlite transaction rolls it back.
        let tx = conn.transaction()?;
        refuse_while_busy(&tx, recording_id)?;

        if let Some(sid) = speaker_id {
            let known: i64 = tx.query_row(
                "SELECT COUNT(*) FROM speakers WHERE recording_id = ?1 AND speaker_id = ?2",
                params![recording_id, sid],
                |r| r.get(0),
            )?;
            if known == 0 {
                // Start keys with error. so core_err can pass them through.
                return Err(crate::error::CoreError::Db(
                    "error.speaker.unknown_for_recording".to_string(),
                ));
            }
        }

        // Check the segment exists before updating to avoid silently losing an edit.
        let current: Option<String> = tx
            .query_row(
                "SELECT speaker_id FROM segments WHERE recording_id = ?1 AND idx = ?2",
                params![recording_id, idx],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| crate::error::CoreError::Db("error.segment.not_found".to_string()))?;

        // Reselecting a speaker leaves summaries fresh.
        if current.as_deref() == speaker_id {
            return Ok(SegmentSpeakerChange {
                changed: false,
                removed_speaker_id: None,
            });
        }

        tx.execute(
            "UPDATE segments SET speaker_id = ?3 WHERE recording_id = ?1 AND idx = ?2",
            params![recording_id, idx, speaker_id],
        )?;
        super::correction::record(&tx, recording_id, idx, current.as_deref(), speaker_id)?;

        // Remove only unused manual speakers. Detected speakers may lack voiceprints on short turns
        // or older recordings.
        let mut removed_speaker_id = None;
        if let Some(old) = current
            .as_deref()
            .filter(|old| *old != crate::merge::SELF_SPEAKER_ID)
        {
            let n = tx.execute(
                "DELETE FROM speakers
                  WHERE recording_id = ?1 AND speaker_id = ?2 AND manual = 1
                    AND display_name IS NULL
                    AND NOT EXISTS (SELECT 1 FROM segments
                                     WHERE recording_id = ?1 AND speaker_id = ?2)
                    AND NOT EXISTS (SELECT 1 FROM speaker_embeddings
                                     WHERE recording_id = ?1 AND speaker_id = ?2)
                    AND NOT EXISTS (SELECT 1 FROM speaker_matches
                                     WHERE recording_id = ?1 AND speaker_id = ?2)",
                params![recording_id, old],
            )?;
            if n > 0 {
                // The next manual speaker can get this number, so it no longer tells who is meant.
                tx.execute(
                    "UPDATE summaries SET stale = 1 WHERE recording_id = ?1",
                    params![recording_id],
                )?;
                removed_speaker_id = Some(old.to_string());
            }
        }

        tx.execute(MARK_EDITED, params![recording_id])?;
        tx.commit()?;
        Ok(SegmentSpeakerChange {
            changed: true,
            removed_speaker_id,
        })
    }

    /// Correct the text of one segment. Return whether the cleaned-up text changed. See
    /// `correct_lines` for the rules.
    pub fn update_segment_text(&self, recording_id: &str, idx: u32, text: &str) -> Result<bool> {
        Ok(self.correct_lines(recording_id, &[(idx, None, text)])? > 0)
    }

    /// Correct the text of several segments, all or none (Issue #617). Return how many changed.
    ///
    /// Refuse with `error.segment.changed` when a line no longer has the text `before`, or is
    /// given twice. The same call with `before` and `after` swapped is the undo.
    pub fn update_segment_texts(
        &self,
        recording_id: &str,
        edits: &[SegmentTextEdit],
    ) -> Result<usize> {
        let edits: Vec<_> = edits
            .iter()
            .map(|e| (e.idx, Some(e.before.as_str()), e.after.as_str()))
            .collect();
        self.correct_lines(recording_id, &edits)
    }

    /// Save corrected lines, each `(idx, expected text, new text)`, in one transaction.
    ///
    /// Trim and collapse line breaks to spaces.
    ///
    /// Reject edits during pending or running processing, excluding title generation.
    ///
    /// Rebuild rec_fts and invalidate summaries once, and only after an actual change.
    fn correct_lines(
        &self,
        recording_id: &str,
        edits: &[(u32, Option<&str>, &str)],
    ) -> Result<usize> {
        let refused = |key: &str| crate::error::CoreError::Db(key.to_string());
        let mut conn = self.conn();
        // Early returns roll back on drop, also the lines that were written already.
        let tx = conn.transaction()?;
        refuse_while_busy(&tx, recording_id)?;
        let mut seen = std::collections::HashSet::new();
        let mut changed = 0;
        for (idx, before, after) in edits {
            let text = clean_line(after);
            if text.is_empty() {
                return Err(refused("error.segment.empty_text"));
            }
            let current: String = tx
                .query_row(
                    "SELECT text FROM segments WHERE recording_id = ?1 AND idx = ?2",
                    params![recording_id, idx],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(|| refused("error.segment.not_found"))?;
            // Compare cleaned-up texts: an undo sends the text as it was before the clean-up.
            let differs = before.is_some_and(|b| clean_line(b) != clean_line(&current));
            if differs || !seen.insert(idx) {
                return Err(refused("error.segment.changed"));
            }
            if current == text {
                continue;
            }
            tx.execute(
                "UPDATE segments SET text = ?3 WHERE recording_id = ?1 AND idx = ?2",
                params![recording_id, idx, text],
            )?;
            // A translation of the old text goes unless another line still has it (ADR-0062). Line
            // by line, because it has to see the moment when a second line gets the new text.
            super::segment_translation::prune(&tx, recording_id, Some(&text))?;
            changed += 1;
        }
        if changed == 0 {
            return Ok(0);
        }
        index_lines(&tx, recording_id)?;
        tx.execute(MARK_EDITED, params![recording_id])?;
        tx.commit()?;
        Ok(changed)
    }

    /// Move one segment to a new speaker.
    ///
    /// Create a numbered S ID matching its label.
    pub fn set_segment_new_speaker(
        &self,
        recording_id: &str,
        idx: u32,
        lang: crate::lang::Lang,
    ) -> Result<Speaker> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        refuse_while_busy(&tx, recording_id)?;

        let current: Option<Option<String>> = tx
            .query_row(
                "SELECT speaker_id FROM segments WHERE recording_id = ?1 AND idx = ?2",
                params![recording_id, idx],
                |r| r.get(0),
            )
            .optional()?;
        let Some(current) = current else {
            return Err(crate::error::CoreError::Db(
                "error.segment.not_found".to_string(),
            ));
        };
        // Keep mic turns with self because reruns identify them by that ID.
        if current.as_deref() == Some(crate::merge::SELF_SPEAKER_ID) {
            return Err(crate::error::CoreError::Db(
                "error.segment.self_speaker".to_string(),
            ));
        }

        let label: Option<String> = tx
            .query_row(
                "SELECT label FROM speakers WHERE recording_id = ?1 AND speaker_id = ?2",
                params![recording_id, current],
                |r| r.get(0),
            )
            .optional()?;
        let in_the_room = label.is_some_and(|label| crate::room::is_room_label(&label));
        let speaker = add_manual_speaker(&tx, recording_id, None, in_the_room, lang)?;
        tx.execute(
            "UPDATE segments SET speaker_id = ?3 WHERE recording_id = ?1 AND idx = ?2",
            params![recording_id, idx, speaker.id],
        )?;
        super::correction::record(
            &tx,
            recording_id,
            idx,
            current.as_deref(),
            Some(&speaker.id),
        )?;
        tx.execute(MARK_EDITED, params![recording_id])?;
        tx.commit()?;
        Ok(speaker)
    }

    /// Replace speaker assignments after rerunning diarization and preserve names where possible.
    #[allow(clippy::too_many_arguments)]
    pub fn replace_speaker_assignments(
        &self,
        recording_id: &str,
        transcript: &Transcript,
        new_speakers: &[Speaker],
        embeddings: &[crate::diarization::SpeakerEmbedding],
        model: &str,
        remap: &[(String, Option<String>)],
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        // Read old speakers first to carry corrections forward (ADR-0060).
        let before = super::correction::before_rerun(&tx, recording_id)?;
        // 1. Update segment speaker IDs without changing text.
        tx.execute(
            "DELETE FROM segments WHERE recording_id = ?1",
            params![recording_id],
        )?;
        insert_segments(&tx, recording_id, transcript)?;
        // 2. Replace speakers and restore mapped display names.
        let remap_name = |id: &str| -> Option<String> {
            remap
                .iter()
                .find(|(sid, _)| sid == id)
                .and_then(|(_, name)| name.clone())
        };
        tx.execute(
            "DELETE FROM speakers WHERE recording_id = ?1",
            params![recording_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO speakers (recording_id, speaker_id, label, display_name)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            for sp in new_speakers {
                let display = sp.display_name.clone().or_else(|| remap_name(&sp.id));
                stmt.execute(params![recording_id, sp.id, sp.label, display])?;
            }
        }
        // 3. Replace all voiceprints to clear old IDs.
        tx.execute(
            "DELETE FROM speaker_embeddings WHERE recording_id = ?1",
            params![recording_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO speaker_embeddings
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
        // 4. Clear links for matching again (ADR-0018), except self.
        //    Its link is made by hand, and the user has no voiceprint to match again (Issue #102).
        tx.execute(
            "DELETE FROM speaker_matches WHERE recording_id = ?1 AND speaker_id <> ?2",
            params![recording_id, crate::merge::SELF_SPEAKER_ID],
        )?;
        // 5. Restore corrected turns to the same person under their new ID (ADR-0060).
        super::correction::carry(&tx, recording_id, before)?;
        // 6. Mark summaries stale after changing assignments.
        tx.execute(
            "UPDATE summaries SET stale = 1 WHERE recording_id = ?1",
            params![recording_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Read speaker IDs and voiceprints for a rerun.
    pub fn get_speaker_embeddings(
        &self,
        recording_id: &str,
    ) -> Result<Vec<crate::diarization::SpeakerEmbedding>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT speaker_id, vector, duration_ms FROM speaker_embeddings
             WHERE recording_id = ?1 ORDER BY speaker_id ASC",
        )?;
        let rows = stmt
            .query_map(params![recording_id], |r| {
                Ok(crate::diarization::SpeakerEmbedding {
                    speaker_id: r.get(0)?,
                    vector: blob_to_f32(&r.get::<_, Vec<u8>>(1)?),
                    duration_ms: r.get::<_, i64>(2)? as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The ids of the speakers made by hand whose lines are all corrections. A new detection need not find
    /// them, because they come back with the corrections. Nothing brings back somebody without any line.
    pub fn speakers_of_corrections_only(&self, recording_id: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT p.speaker_id FROM speakers p WHERE p.recording_id = ?1 AND p.manual = 1
                AND EXISTS (
                    SELECT 1 FROM speaker_corrections c
                     WHERE c.recording_id = p.recording_id AND c.corrected = p.speaker_id)
                AND NOT EXISTS (
                    SELECT 1 FROM segments s
                     WHERE s.recording_id = p.recording_id AND s.speaker_id = p.speaker_id
                       AND s.idx NOT IN (
                           SELECT idx FROM speaker_corrections WHERE recording_id = p.recording_id))",
        )?;
        let ids = stmt.query_map(params![recording_id], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Append a summary to an existing recording.
    pub fn save_summary(&self, recording_id: &str, summary: &Summary) -> Result<i64> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let summary_id = insert_summary(&tx, recording_id, summary, 0, false)?;
        tx.commit()?;
        super::passage::tidy_up_if_owed(&conn);
        Ok(summary_id)
    }

    /// Save a summary along with the transcript snapshot used to generate it.
    ///
    /// Within this transaction, compare stored indices, text and speaker IDs to the snapshot. Mark
    /// the summary stale if anything changed during generation. Use positional indices as on insert
    /// because UI segments may omit idx.
    ///
    /// `speakers` have the names that are in the summary. A speaker who has another name by now is
    /// treated as if named after the save (ADR-0082).
    ///
    /// Return the inserted row ID and the summary as stored.
    pub fn save_summary_for_transcript(
        &self,
        recording_id: &str,
        summary: &Summary,
        transcript: &Transcript,
        speakers: &[Speaker],
    ) -> Result<(i64, Summary)> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let stored: Vec<(u32, String, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT idx, text, speaker_id FROM segments WHERE recording_id = ?1 ORDER BY idx",
            )?;
            let rows = stmt
                .query_map(params![recording_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let stale = stored.len() != transcript.segments.len()
            || stored.iter().zip(&transcript.segments).enumerate().any(
                |(i, ((idx, text, speaker), seg))| {
                    *idx as usize != i || *text != seg.text || *speaker != seg.speaker_id
                },
            );
        let summary_id = insert_summary(&tx, recording_id, summary, i64::from(stale), false)?;
        for known in speakers {
            let name = known.display_name.as_deref();
            speaker::follow_name(&tx, recording_id, &known.id, name, Some(summary_id))?;
        }
        let (content, stale) = tx.query_row(
            "SELECT content, stale FROM summaries WHERE id = ?1",
            params![summary_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let saved = Summary {
            template_id: summary.template_id.clone(),
            content,
            action_items: read_action_items(&tx, summary_id)?,
            stale,
        };
        tx.commit()?;
        super::passage::tidy_up_if_owed(&conn);
        Ok((summary_id, saved))
    }

    /// Save a summary that the user corrected by hand as a new version (Issue #590), so
    /// `restore_previous_summary` with the returned row ID takes it back.
    ///
    /// `before` is the text the user started from. When the newest version has another one, or there is
    /// none, nothing changes and the error is `error.summary.changed`. White space alone is
    /// `error.summary.empty`. The new version is as much out of date as the one before.
    pub fn edit_summary(
        &self,
        recording_id: &str,
        template_id: &str,
        before: &str,
        content: &str,
    ) -> Result<(i64, Summary)> {
        if content.trim().is_empty() {
            return Err(CoreError::Db("error.summary.empty".to_string()));
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let changed = || CoreError::Db("error.summary.changed".to_string());
        let newest = newest_summary_id(&tx, recording_id, template_id)?.ok_or_else(changed)?;
        let (saved, stale): (String, i64) = tx.query_row(
            "SELECT content, stale FROM summaries WHERE id = ?1",
            params![newest],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if saved != before {
            return Err(changed());
        }
        // Only the minutes get their to-dos from the text, as in `finish_summary` (Issue #318).
        // Minutes from before #222 have a to-do section but no stored to-dos: a correction elsewhere in
        // the text adds none.
        let to_dos = parse_action_items(content);
        let from_text = template_id == "minutes"
            && (has_todo_section(before) || has_todo_section(content))
            && to_dos != parse_action_items(before);
        let mut summary = Summary {
            template_id: template_id.to_owned(),
            content: content.to_owned(),
            action_items: if from_text {
                to_dos
            } else {
                read_action_items(&tx, newest)?
            },
            stale: stale != 0,
        };
        let summary_id = insert_summary(&tx, recording_id, &summary, stale, true)?;
        // With the ticks that were carried over.
        summary.action_items = read_action_items(&tx, summary_id)?;
        // Tidying up the whole file would make every correction slow, so what is owed waits for new minutes, the
        // next removal or the next start.
        tx.commit()?;
        Ok((summary_id, summary))
    }

    /// Whether `restore_previous_summary` can go back from this version.
    pub fn has_earlier_summary(&self, summary_id: i64) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT COUNT(*) > 1 FROM summaries s JOIN summaries n
               ON n.recording_id = s.recording_id AND n.template_id = s.template_id
             WHERE n.id = ?1",
            params![summary_id],
            |r| r.get(0),
        )?)
    }

    /// Undo the latest redo of one template (Issue #223): delete its newest saved version and
    /// return the version before it, which the detail view shows again. `None` (and no change)
    /// when there is no earlier version. Every redo inserts a row (`save_summary`), so the
    /// earlier versions are still in the table; `get_recording_detail` shows the newest.
    /// `summary_id` is the row the redo saved (`save_summary`'s return value): when the newest
    /// version is another row, a later redo has replaced it and nothing changes (Issue #287).
    pub fn restore_previous_summary(
        &self,
        recording_id: &str,
        template_id: &str,
        summary_id: i64,
    ) -> Result<Option<Summary>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let rows: Vec<(i64, String, bool)> = {
            let mut stmt = tx.prepare(
                "SELECT id, content, stale FROM summaries
                 WHERE recording_id = ?1 AND template_id = ?2
                 ORDER BY created_at DESC, id DESC LIMIT 2",
            )?;
            let rows = stmt
                .query_map(params![recording_id, template_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let [newest, previous] = rows.as_slice() else {
            return Ok(None);
        };
        if newest.0 != summary_id {
            return Ok(None);
        }
        tx.execute(
            "DELETE FROM action_items WHERE summary_id = ?1",
            params![newest.0],
        )?;
        tx.execute("DELETE FROM summaries WHERE id = ?1", params![newest.0])?;
        let action_items = read_action_items(&tx, previous.0)?;
        tx.commit()?;
        Ok(Some(Summary {
            template_id: template_id.to_owned(),
            content: previous.1.clone(),
            action_items,
            stale: previous.2,
        }))
    }

    /// One saved summary's to-dos as stored, with `done` carried over by a redo (Issue #337).
    pub fn action_items(&self, summary_id: i64) -> Result<Vec<ActionItem>> {
        read_action_items(&self.conn(), summary_id)
    }

    /// Tick or untick the to-do at `index` of the newest version of one template, which the
    /// detail view shows (Issue #337). `text` is the to-do the user saw: when the saved one at
    /// that position differs or is missing (the minutes were made again), nothing changes and
    /// the error is `error.action_item.changed`. Does not mark the summary out of date.
    pub fn set_action_item_done(
        &self,
        recording_id: &str,
        template_id: &str,
        index: usize,
        text: &str,
        done: bool,
    ) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let changed = || CoreError::Db("error.action_item.changed".to_string());
        let summary_id = newest_summary_id(&tx, recording_id, template_id)?.ok_or_else(changed)?;
        let saved: Option<String> = tx
            .query_row(
                "SELECT text FROM action_items WHERE summary_id = ?1 AND idx = ?2",
                params![summary_id, index as i64],
                |r| r.get(0),
            )
            .optional()?;
        if saved.as_deref() != Some(text) {
            return Err(changed());
        }
        tx.execute(
            "UPDATE action_items
             SET done_at = CASE WHEN ?3 THEN COALESCE(done_at, datetime('now')) END
             WHERE summary_id = ?1 AND idx = ?2",
            params![summary_id, index as i64, done],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The newest minutes of a recording for a question about several (ADR-0096). Without minutes its summary,
    /// else the newest text of another template. `None` without any, or without the recording. Also whether the
    /// transcript was changed since they were made.
    pub fn minutes_text(&self, recording_id: &str) -> Result<Option<(String, bool)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT content, stale <> 0 FROM summaries
                 WHERE recording_id = ?1 AND trim(content) <> ''
                 ORDER BY CASE template_id WHEN 'minutes' THEN 0 WHEN 'summary' THEN 1 ELSE 2 END,
                   created_at DESC, id DESC LIMIT 1",
                params![recording_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// The to-dos not ticked yet in every recording, from the newest version of each template
    /// only (older versions kept for "Undo" are left out), in one query (Issue #342). Newest
    /// recording first, then in the order that `DetailView.tsx` shows: the built-in templates
    /// (`ORDER` there), then the others by their oldest version (`f`). A reader of a DB older
    /// than v12 (no `done_at`) sees every to-do as open.
    pub fn list_open_action_items(&self) -> Result<Vec<OpenActionItem>> {
        let conn = self.conn();
        let open = if column_exists(&conn, "action_items", "done_at")? {
            "a.done_at IS NULL"
        } else {
            "1"
        };
        let is_old = if column_exists(&conn, "summaries", "stale")? {
            "s.stale IN (1, 2)"
        } else {
            "0"
        };
        let mut stmt = conn.prepare(&format!(
            "SELECT r.id, r.title, r.created_at, r.source_type, s.template_id, a.idx, a.text,
                    a.assignee, a.due, r.duration_ms, {is_old}
             FROM action_items a
             JOIN summaries s ON s.id = a.summary_id
             JOIN recordings r ON r.id = s.recording_id
             JOIN summaries f ON f.id = (
               SELECT id FROM summaries WHERE recording_id = s.recording_id
                 AND template_id = s.template_id
               ORDER BY created_at ASC, id ASC LIMIT 1
             )
             WHERE {open} AND s.id = (
               SELECT id FROM summaries WHERE recording_id = s.recording_id
                 AND template_id = s.template_id
               ORDER BY created_at DESC, id DESC LIMIT 1
             )
             ORDER BY r.created_at DESC, r.id DESC,
               CASE s.template_id WHEN 'summary' THEN 0 WHEN 'minutes' THEN 1
                 WHEN 'action_items' THEN 2 ELSE 3 END,
               f.created_at ASC, f.id ASC, a.idx ASC"
        ))?;
        let mut named = Vec::new();
        if table_exists(&conn, "speakers")? {
            let mut speakers = conn.prepare(
                "SELECT p.recording_id, p.speaker_id, p.display_name FROM speakers p
                 JOIN recordings r ON r.id = p.recording_id
                 WHERE p.display_name IS NOT NULL
                 ORDER BY r.created_at DESC, r.id DESC, p.speaker_id",
            )?;
            let row = |r: &rusqlite::Row<'_>| Ok((r.get(0)?, r.get(1)?, r.get(2)?));
            named = speakers
                .query_map([], row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        let owners = Owners::new(&named);
        let rows = stmt.query_map([], |r| {
            let recording_id: String = r.get(0)?;
            let assignee: Option<String> = r.get(7)?;
            let owner = owners.find(assignee.as_deref().unwrap_or_default(), &recording_id);
            // A speaker can have another name since the minutes were made, and somebody else this one.
            let is_old: bool = r.get(10)?;
            Ok(OpenActionItem {
                recording_id,
                recording_title: r.get(1)?,
                recording_created_at: r.get(2)?,
                recording_source_type: source_type_from_str(&r.get::<_, String>(3)?),
                template_id: r.get(4)?,
                index: r.get::<_, i64>(5)? as usize,
                text: r.get(6)?,
                people: owner.people,
                owner_is_clear: owner.is_clear && !is_old,
                assignee,
                due: r.get(8)?,
                recording_duration_ms: r.get::<_, i64>(9)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Store the mic-vs-system start offset of a meeting recording (Issue #65). Positive
    /// means the mic track started later. Kept on the row so re-processing produces the
    /// same merge. A missing row is a no-op.
    pub fn set_mic_offset_ms(&self, recording_id: &str, offset_ms: i64) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE recordings SET mic_offset_ms = ?1 WHERE id = ?2",
            params![offset_ms, recording_id],
        )?;
        Ok(())
    }

    /// The stored start offset; `None` for single-track recordings, rows older than
    /// schema v6, and unknown ids.
    pub fn get_mic_offset_ms(&self, recording_id: &str) -> Result<Option<i64>> {
        use rusqlite::OptionalExtension;
        let conn = self.conn();
        let v: Option<Option<i64>> = conn
            .query_row(
                "SELECT mic_offset_ms FROM recordings WHERE id = ?1",
                params![recording_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v.flatten())
    }

    /// Store where the language of a recording changes (Issue #355). Refuses a list that does
    /// not start at 0, does not go up in time, has a language other than `ja`/`en` or has more
    /// than 500 entries. An empty list means nobody switched and is stored as NULL. One entry is
    /// a meeting in one language that is not the one in Settings (ADR-0061).
    pub fn set_language_switches(
        &self,
        recording_id: &str,
        switches: &[LanguageSwitch],
    ) -> Result<()> {
        let valid = switches.first().is_none_or(|s| s.at_ms == 0)
            && switches.windows(2).all(|w| w[0].at_ms < w[1].at_ms)
            && switches
                .iter()
                .all(|s| s.language == "ja" || s.language == "en")
            && switches.len() <= 500;
        if !valid {
            return Err(CoreError::Db("invalid language switches".into()));
        }
        let json = match switches {
            [] => None,
            _ => Some(serde_json::to_string(switches).map_err(|e| CoreError::Db(e.to_string()))?),
        };
        self.conn().execute(
            "UPDATE recordings SET language_switches = ?1 WHERE id = ?2",
            params![json, recording_id],
        )?;
        Ok(())
    }

    /// The stored switches; empty when nobody switched, before schema v13 and for unknown ids.
    pub fn get_language_switches(&self, recording_id: &str) -> Result<Vec<LanguageSwitch>> {
        use rusqlite::OptionalExtension;
        let json: Option<Option<String>> = self
            .conn()
            .query_row(
                "SELECT language_switches FROM recordings WHERE id = ?1",
                params![recording_id],
                |r| r.get(0),
            )
            .optional()?;
        match json.flatten() {
            Some(json) => serde_json::from_str(&json).map_err(|e| CoreError::Db(e.to_string())),
            None => Ok(Vec::new()),
        }
    }

    /// List newest recordings first.
    pub fn list_recordings(&self) -> Result<Vec<Recording>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, source_type, title, duration_ms, sample_rate, created_at
             FROM recordings ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_recording)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// List newest recordings with status (Issue #109).
    pub fn list_recording_rows(&self) -> Result<Vec<RecordingRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT r.id, r.source_type, r.title, r.duration_ms, r.sample_rate, r.created_at,
                    (SELECT COUNT(*) FROM segments s WHERE s.recording_id = r.id),
                    (SELECT COUNT(*) FROM speakers sp WHERE sp.recording_id = r.id),
                    (SELECT COUNT(*) FROM summaries su WHERE su.recording_id = r.id),
                    j.kind, j.status, j.error
             FROM recordings r
             LEFT JOIN jobs j ON j.id = (
               SELECT id FROM jobs WHERE recording_id = r.id AND {}
               ORDER BY created_at DESC, rowid DESC LIMIT 1
             )
             ORDER BY r.created_at DESC",
            super::job::not_background_kind("kind")
        ))?;
        let rows = stmt.query_map([], |r| {
            let kind: Option<String> = r.get(9)?;
            Ok(RecordingRow {
                recording: row_to_recording(r)?,
                segment_count: r.get::<_, i64>(6)? as u32,
                speaker_count: r.get::<_, i64>(7)? as u32,
                summary_count: r.get::<_, i64>(8)? as u32,
                latest_job: match kind {
                    Some(kind) => Some(JobBrief {
                        kind,
                        status: r.get(10)?,
                        error: r.get(11)?,
                    }),
                    None => None,
                },
                tags: Vec::new(),
                people: Vec::new(),
            })
        })?;
        let mut rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut tags = super::tag::all_tags(&conn)?;
        let mut people = super::speaker::all_people(&conn)?;
        for row in &mut rows {
            row.tags = tags.remove(&row.recording.id).unwrap_or_default();
            row.people = people.remove(&row.recording.id).unwrap_or_default();
        }
        Ok(rows)
    }

    /// Load a recording with its transcript and summaries.
    pub fn get_recording_detail(&self, recording_id: &str) -> Result<Option<RecordingDetail>> {
        let conn = self.conn();

        // Read the recording and language, or return None.
        let rec_row = conn
            .query_row(
                // Columns 0–5 map to the recording.
                "SELECT id, source_type, title, duration_ms, sample_rate, created_at, language
                 FROM recordings WHERE id = ?1",
                params![recording_id],
                |r| {
                    let recording = row_to_recording(r)?;
                    let language: Option<String> = r.get(6)?;
                    Ok((recording, language))
                },
            )
            .optional()?;
        let Some((recording, language)) = rec_row else {
            return Ok(None);
        };

        // Preserve segment order by idx.
        let segments = {
            let mut stmt = conn.prepare(
                "SELECT idx, start_ms, end_ms, text, speaker_id FROM segments
                 WHERE recording_id = ?1 ORDER BY idx ASC",
            )?;
            let rows = stmt
                .query_map(params![recording_id], |r| {
                    Ok(Segment {
                        idx: r.get::<_, i64>(0)? as u32,
                        start_ms: r.get::<_, i64>(1)? as u64,
                        end_ms: r.get::<_, i64>(2)? as u64,
                        text: r.get(3)?,
                        speaker_id: r.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };

        // Load summaries oldest first with their action items.
        let sum_rows = {
            // Pre-v5 read-only databases lack the stale column.
            let stale_col = if column_exists(&conn, "summaries", "stale")? {
                "stale"
            } else {
                "0"
            };
            let mut stmt = conn.prepare(&format!(
                "SELECT id, template_id, content, {stale_col} FROM summaries
                 WHERE recording_id = ?1 ORDER BY created_at ASC, id ASC"
            ))?;
            let rows = stmt
                .query_map(params![recording_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)? != 0,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        // Keep the latest summary per recording and template in first-seen order.
        let mut summaries: Vec<Summary> = Vec::with_capacity(sum_rows.len());
        for (sid, template_id, content, stale) in sum_rows {
            let action_items = read_action_items(&conn, sid)?;
            let summary = Summary {
                template_id,
                content,
                action_items,
                stale,
            };
            match summaries
                .iter_mut()
                .find(|s| s.template_id == summary.template_id)
            {
                Some(slot) => *slot = summary, // Replace with the regenerated version
                None => summaries.push(summary),
            }
        }

        // Return an empty list without speakers.
        let speakers = {
            let has_speakers = conn
                .query_row(
                    "SELECT 1 FROM sqlite_master WHERE type='table' AND name='speakers'",
                    [],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if has_speakers {
                let mut stmt = conn.prepare(
                    "SELECT speaker_id, label, display_name FROM speakers
                     WHERE recording_id = ?1 ORDER BY speaker_id ASC",
                )?;
                let rows = stmt
                    .query_map(params![recording_id], |r| {
                        Ok(Speaker {
                            id: r.get(0)?,
                            label: r.get(1)?,
                            display_name: r.get(2)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            } else {
                Vec::new()
            }
        };

        // Look up active jobs only if the v5 jobs table exists.
        let active_job = if table_exists(&conn, "jobs")? {
            super::job::active_job_row(&conn, recording_id)?
        } else {
            None
        };

        Ok(Some(RecordingDetail {
            recording,
            transcript: Transcript { language, segments },
            summaries,
            speakers,
            active_job,
        }))
    }

    /// Rename the recording. Missing or blank titles become NULL.
    pub fn rename_recording(&self, recording_id: &str, title: Option<&str>) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        set_title(&tx, recording_id, title)?;
        tx.commit()?;
        Ok(())
    }

    /// Save a title that was made from the transcript when it had `lines` lines and the title was `was`. False
    /// when either is different by now: the title may name what the user removed meanwhile (ADR-0095).
    pub fn save_made_title(
        &self,
        recording_id: &str,
        title: &str,
        was: Option<&str>,
        lines: usize,
    ) -> Result<bool> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let fits: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM recordings WHERE id = ?1 AND title IS ?2)
                AND (SELECT COUNT(*) FROM segments WHERE recording_id = ?1) = ?3",
            params![recording_id, was, lines as i64],
            |r| r.get(0),
        )?;
        if fits {
            set_title(&tx, recording_id, Some(title))?;
            tx.commit()?;
        }
        Ok(fits)
    }

    /// Delete a recording and cascade to dependent rows.
    pub fn delete_recording(&self, recording_id: &str) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM rec_fts WHERE recording_id = ?1",
            params![recording_id],
        )?;
        tx.execute(
            "DELETE FROM recordings WHERE id = ?1",
            params![recording_id],
        )?;
        tx.commit()?;
        Ok(())
    }
}
