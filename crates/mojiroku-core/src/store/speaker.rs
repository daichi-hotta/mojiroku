//! 話者の改名 + 話者ライブラリ（クロス会議の声紋照合・ADR-0018）。mod.rs から分割。
use super::*;

impl SqliteStore {
    /// 話者の表示名（改名）を更新する。`display_name` が None なら既定ラベルへ戻す（NULL）。
    /// 該当録音・話者が無ければ 0 行更新で no-op（エラーにしない）。
    pub fn rename_speaker(
        &self,
        recording_id: &str,
        speaker_id: &str,
        display_name: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE speakers SET display_name = ?3
             WHERE recording_id = ?1 AND speaker_id = ?2",
            params![recording_id, speaker_id, display_name],
        )?;
        Ok(())
    }

    /// 話者ごとの声紋（重心, L2 正規化済み）を保存する。`save_recording` 後に呼ぶ派生データ。
    /// 同一 (recording, speaker) は置換。空なら no-op。`model` は埋め込みモデル名（差し替え検知用）。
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

    /// ライブラリ人物を 1 件登録。`id` はアプリ層が採番（UUID）。
    pub fn add_library_speaker(&self, id: &str, name: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO speaker_library (id, name) VALUES (?1, ?2)",
            params![id, name],
        )?;
        Ok(())
    }

    /// 登録話者の一覧（名前昇順）。`identified_count` はその人が出てくる録音の数
    /// （1 つの録音で 2 人の話者に分かれていても 1 と数える）。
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

    /// 登録話者の改名。
    pub fn rename_library_speaker(&self, id: &str, name: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE speaker_library SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    /// 登録話者の削除（FK CASCADE で speaker_matches も消える）。
    pub fn delete_library_speaker(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM speaker_library WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// 録音話者をライブラリ人物へ対応づけ（確定 or サジェスト採用）。同一話者は置換。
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

    /// 「この人ではない」 (Issue #227, ADR-0058): unlink the speaker, clear its name, and
    /// remember that the person is not in this recording, so auto-naming after a redo does not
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
        tx.execute(
            "UPDATE speakers SET display_name = NULL WHERE recording_id = ?1 AND speaker_id = ?2",
            params![recording_id, speaker_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 録音話者の対応づけを解除。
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
    /// Undo is the speaker chip's 「この人ではない」, which unlinks and clears the name.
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
        let picks = pick_auto_names(&suggestions, |sid| names.get(sid).cloned(), &rejected);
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

    /// 録音の各話者を話者ライブラリへ 1:N 照合（サジェスト先行・ADR-0018）。
    /// - ライブラリ人物の声紋 = その人物へ対応づけ済み話者声紋の平均（L2）。**現録音は除外**
    ///   （leave-one-recording-out。同一録音での自明な一致を避け、スパイクの評価系と一致させる）。
    /// - 最小エンロール尺未満の話者は `below_enroll_gate=true` で候補を返さない。
    /// - ここでは確定しない（confidence/margin を返すだけ）。明確な一致だけを自動で名付けるのは
    ///   [`SqliteStore::auto_name_speakers`]（ADR-0058）。
    pub fn identify_speakers(&self, recording_id: &str) -> Result<Vec<SpeakerMatchSuggestion>> {
        let conn = self.conn();

        // 現録音の話者声紋（speaker_id, vector, duration_ms）。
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

        // 既存の確定リンク（speaker_id -> library_id）。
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

        // ライブラリ人物 → 声紋集合（現録音は除外）。matches を embeddings に join。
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
        // 人物ごとに重心（平均 → L2）。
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
            // cosine ランキング（vec も centroid も L2 正規化済み → dot = cosine）。
            let mut scored: Vec<(f64, &str, &str)> = library
                .iter()
                .filter(|(_, _, c)| c.len() == vec.len()) // 次元不一致（別モデル）は除外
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
/// keeps the voice in that person's voiceprint and offers 「この人ではない」. Any other name
/// is the user's and is left alone.
///
/// People in `rejected` (「この人ではない」 in this recording) are never picked.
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
    use super::*;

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
        // After a redo the name 「P1 name」 was carried forward but the link was dropped.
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
}
