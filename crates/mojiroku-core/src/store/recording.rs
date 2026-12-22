//! Recording の CRUD（保存 / 一覧 / 詳細 / 改名 / 削除）。mod.rs から分割。
use super::*;

/// transcript の segments を idx 昇順で INSERT する（save_recording / replace_* で共通）。
/// 呼び出し側が事前に既存 segments を DELETE 済みであること（差し替え時）。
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

/// 要約 1 件とアクションアイテムを INSERT し、要約の行 id を返す（save_summary* で共通）。
fn insert_summary(
    tx: &rusqlite::Transaction<'_>,
    recording_id: &str,
    summary: &Summary,
    stale: bool,
) -> Result<i64> {
    // A to-do takes the done_at of the version before's to-do with exactly its text, paired
    // one to one in order, so one finished copy never finishes two (Issue #337).
    let previous = newest_summary_id(tx, recording_id, &summary.template_id)?;
    let mut previous: Vec<(String, Option<String>)> = tx
        .prepare("SELECT text, done_at FROM action_items WHERE summary_id = ?1 ORDER BY idx")?
        .query_map(params![previous], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // created_at は DDL の DEFAULT (datetime('now')) に任せる。
    tx.execute(
        "INSERT INTO summaries (recording_id, template_id, content, stale)
         VALUES (?1, ?2, ?3, ?4)",
        params![recording_id, summary.template_id, summary.content, stale],
    )?;
    let summary_id = tx.last_insert_rowid();
    let mut stmt = tx.prepare(
        "INSERT INTO action_items (summary_id, idx, text, assignee, due, done_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (i, item) in summary.action_items.iter().enumerate() {
        let pair = previous.iter().position(|(text, _)| *text == item.text);
        let done_at = pair.and_then(|p| previous.remove(p).1);
        stmt.execute(params![
            summary_id,
            i as i64,
            item.text,
            item.assignee,
            item.due,
            done_at
        ])?;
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

/// speakers 行を丸ごと差し替える（既存を DELETE → INSERT）。空なら削除のみ。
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

/// 既存の既定ラベル（話者N/相手N と Speaker N/Guest N）から、その録音のラベルの言語を読む。
/// 名前を付けた話者のラベルも既定のまま残るので、たいていは分かる。分からなければ None。
pub(super) fn labels_lang(labels: &[String]) -> Option<crate::lang::Lang> {
    labels.iter().find_map(|l| {
        if l.starts_with("話者") || l.starts_with("相手") {
            Some(crate::lang::Lang::Ja)
        } else if l.starts_with("Speaker ") || l.starts_with("Guest ") {
            Some(crate::lang::Lang::En)
        } else {
            None
        }
    })
}

/// 声の手がかりを持たない、手で作った話者（`speakers.manual = 1`）を 1 人足す。「別の人にする」と、
/// 話者分離をやり直しても残す訂正（ADR-0060）が使う。id とラベルの決め方は `set_segment_new_speaker`。
pub(super) fn add_manual_speaker(
    conn: &Connection,
    recording_id: &str,
    display_name: Option<&str>,
    lang: crate::lang::Lang,
) -> Result<Speaker> {
    // 話者行の無い id が発言側に残っていることもあるので、両方の表から採番する。
    // 声紋とライブラリ紐づけの表も見る。`replace_transcript` はこれらを消さないので、
    // そこに残る id を再利用すると、新しい話者が以前の別人の声紋と紐づけを引き継いでしまう。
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
    // ラベルは録音の既存ラベルの言語に合わせる（ラベルはジョブの言語で固定されている。
    // 今のアプリの言語で付けると「相手1・相手2」の隣に「Guest 3」が並ぶ）。既存ラベルから
    // 言語が分からないときだけ `lang`（アプリの言語）を使う。
    let labels: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT label FROM speakers WHERE recording_id = ?1 AND speaker_id <> ?2")?;
        let rows = stmt.query_map(params![recording_id, crate::merge::SELF_SPEAKER_ID], |r| {
            r.get::<_, String>(0)
        })?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    // 自分の行のラベル（「あなた」/「You」）も言語の手がかりにする。相手が見つからず自分の行だけの
    // 会議でも、アプリの言語で「Guest 1」が「あなた」の隣に並ばないように（Issue #260）。
    // 番号の数には入れない（`labels` には足さない）。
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
    // 2 トラックの会議の相手は「相手N」/「Guest N」で並ぶ（`merge::guest_speaker`）。新しい人も同じ形にする
    // （en の "Speaker N" は通常録音の既定ラベルと紛れる）。会議でも片方のトラックだけで文字起こしした
    // ものは「話者N」なので、形は録音の種類ではなく、自分の行があるか・既存ラベルが相手N かで決める。
    let meeting = self_label.is_some()
        || labels
            .iter()
            .any(|l| l.starts_with("相手") || l.starts_with("Guest "));
    // 番号は今いる人数の次から始める。要約のプロンプトは話者を id から「話者N」と呼ぶ
    // （`summarize::speaker_label`）ので、id とラベルは必ず同じ番号にする。その番号の id が 4 つの表の
    // どこかで使われている（声紋・紐づけに残る id）か、同じラベルが既にあれば、次の番号へ送る。
    let mut n = labels.len();
    let speaker = loop {
        let id = format!("S{}", n + 1);
        let base = Speaker {
            id,
            label: crate::lang::default_speaker_label(n + 1, lang),
            display_name: display_name.map(str::to_string),
        };
        let candidate = if meeting {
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

/// 録音に pending/running のジョブ（title は除く）があれば `error.segment.busy` を返す。ジョブは開始時に
/// 発言を読んで終わりに書き戻すので、その間に直した本文や話者は失われる。
fn refuse_while_busy(conn: &Connection, recording_id: &str) -> Result<()> {
    if super::job::active_job_row(conn, recording_id)?.is_some() {
        return Err(crate::error::CoreError::Db(
            "error.segment.busy".to_string(),
        ));
    }
    Ok(())
}

/// `set_segment_speaker` の結果。`changed` は実際に変えたか、`removed_speaker_id` は発言ゼロになって
/// 消した話者（「別の人にする」で作った話者だけ。Issue #260）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SegmentSpeakerChange {
    pub changed: bool,
    pub removed_speaker_id: Option<String>,
}

impl SqliteStore {
    /// transcribe 完了時に Recording + Transcript（+ 話者）を 1 トランザクションで保存。
    /// `speakers` は話者分離を行った場合のみ非空。各 `speaker.id` は segment.speaker_id と一致する。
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
        // FTS 同期: 1 録音 = 1 行（title + segment.text を idx 昇順で改行連結）。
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

    /// 録音行だけを先に作る（文字起こし前・ADR-0024）。segments/speakers は無し、language は NULL。
    /// rec_fts は空 body の 1 行を作っておく（タイトル検索は即可、本文は `replace_transcript` が UPDATE で埋める）。
    /// 停止/取込コマンドが呼び、STT はジョブキュー経由で後から `replace_transcript` する。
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

    /// 文字起こしジョブ完了時に transcript（+話者）を差し替える（再処理・冪等）。
    /// 既存 segments/speakers を消して入れ直し、rec_fts 本文・language を更新する。
    /// duration_ms は**未確定（0）のときだけ**最終 segment 末尾で埋める（mic/会議は停止時に正確値が
    /// 入っているので上書きしない。file は 0 で取り込むのでここで確定する）。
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
        // Translations of texts that the new transcript still has stay (ADR-0062).
        super::segment_translation::prune(&tx, recording_id)?;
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

    /// 発言 1 件の話者を差し替える（発言単位の手動訂正・Issue #19）。
    ///
    /// 対象は `(recording_id, idx)` で指す。`idx` は `get_recording_detail` が返す値
    /// （`insert_segments` が `enumerate()` で採番した連番）。
    ///
    /// `speaker_id` に `Some` を渡す場合、**その話者が当該録音の `speakers` に実在すること**を
    /// 検証する。存在しない id を許すと、改名 UI に出ない話者が発言側にだけ生まれる
    /// （`speakers` の id 集合と `segments.speaker_id` の集合がズレる）。
    /// `None` は「話者不明に戻す」。
    ///
    /// **移動元の話者行はたいてい消さない。** 最後の 1 発言を移して発言ゼロになっても
    /// `speakers` 行・声紋・ライブラリ紐づけは残す（訂正を戻せるようにするため）。
    /// ただし「別の人にする」で作った話者（`speakers.manual = 1`）が、表示名も声紋もライブラリ紐づけも
    /// 無いまま発言ゼロになったときは、同じトランザクションで行を消す。残すと消す操作の無い空のチップが残る（Issue #260）。
    /// 会議の自分の行（`self`）は消さない。
    ///
    /// 既存要約は stale にする（要約本文に話者名が出るため）。
    /// 本文は変わらないので `rec_fts` は触らない。
    ///
    /// **戻り値の `changed` は「実際に変えたか」。** 同じ話者を選び直したときは `false` を返して何もしない。
    /// 呼び出し側（UI）はこれを見て「要約が古い」の表示を出し分ける — 真偽を知っているのは
    /// ここだけなので、UI 側で現在値と比較させない（UI の値が DB と一致している前提に依存してしまう）。
    /// `removed_speaker_id` は上の規則で消した話者（UI はそのチップを外す）。
    ///
    /// 文字起こし・話者分離のジョブが待ちか実行中なら `error.segment.busy` で拒否する（`refuse_while_busy`）。
    pub fn set_segment_speaker(
        &self,
        recording_id: &str,
        idx: u32,
        speaker_id: Option<&str>,
    ) -> Result<SegmentSpeakerChange> {
        let mut conn = self.conn();
        // rusqlite の Transaction は DropBehavior 既定が Rollback。以降の早期 return では
        // tx が drop された時点で自動的にロールバックされる（明示の rollback は不要）。
        let tx = conn.transaction()?;
        refuse_while_busy(&tx, recording_id)?;

        if let Some(sid) = speaker_id {
            let known: i64 = tx.query_row(
                "SELECT COUNT(*) FROM speakers WHERE recording_id = ?1 AND speaker_id = ?2",
                params![recording_id, sid],
                |r| r.get(0),
            )?;
            if known == 0 {
                // キーは `error.` 始まりにする。コマンド層の core_err が Display 接頭辞を外す。
                return Err(crate::error::CoreError::Db(
                    "error.speaker.unknown_for_recording".to_string(),
                ));
            }
        }

        // 対象が存在するかを先に見る（存在しない idx を黙って 0 行更新にすると、
        // 訂正が失われたことに気づけない）。
        let current: Option<String> = tx
            .query_row(
                "SELECT speaker_id FROM segments WHERE recording_id = ?1 AND idx = ?2",
                params![recording_id, idx],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| crate::error::CoreError::Db("error.segment.not_found".to_string()))?;

        // 同じ話者を選び直しただけなら何もしない。要約を stale にすると 7B モデルでの
        // 作り直しが分単位で走るため、内容が変わっていないのに促すのは害。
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

        // 移動元が「別の人にする」で作った話者（`manual = 1`）で、表示名・声紋・紐づけも発言も無ければ消す。
        // 声紋の無い分離済みの話者（短いターンだけのクラスタ・旧録音）は消さない。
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
                removed_speaker_id = Some(old.to_string());
            }
        }

        tx.execute(
            "UPDATE summaries SET stale = 1 WHERE recording_id = ?1",
            params![recording_id],
        )?;
        tx.commit()?;
        Ok(SegmentSpeakerChange {
            changed: true,
            removed_speaker_id,
        })
    }

    /// 発言 1 件の本文を書き換える（文字起こしの手動訂正・Issue #294）。
    ///
    /// 前後の空白は落とし、本文中の改行（CR・LF・垂直タブ・改ページ・U+0085・U+2028・U+2029）は
    /// 空白 1 つにする（1 発言 = 1 行のまま、検索・書き出し・要約プロンプトに渡るように）。
    /// 空になる本文は `error.segment.empty_text`、存在しない発言は `error.segment.not_found` で
    /// 拒否し、どちらも何も変えない。
    ///
    /// 録音に pending/running のジョブ（title は除く）があれば `error.segment.busy` で拒否する。
    /// ジョブは開始時に本文を読むので、途中の訂正は話者の再分離で古い本文に戻るか、古い本文から
    /// 作った要約が stale でないまま保存される。判定は同じトランザクションの中で `active_job_row`。
    /// `summarize` コマンドによる議事録・要約の作成はジョブではない（`jobs` 表に行を作らない）ので
    /// ここでは判定できない。その 2 つ目の判定は Tauri コマンド `update_segment_text` 側で、
    /// `SummarizeCancels` に開いた ticket があるかを見て同じ `error.segment.busy` を返す。
    ///
    /// 同じトランザクションで `rec_fts` の本文を作り直し、既存要約を stale にする。時刻・話者・
    /// 他の発言・`rec_fts` のタイトルは触らない。
    ///
    /// **戻り値は「実際に変えたか」。** 整えた本文が保存済みと同じなら `false` を返して何もしない。
    pub fn update_segment_text(&self, recording_id: &str, idx: u32, text: &str) -> Result<bool> {
        let text = text
            .split(|c: char| {
                matches!(
                    c,
                    '\r' | '\n' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                )
            })
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            return Err(crate::error::CoreError::Db(
                "error.segment.empty_text".to_string(),
            ));
        }

        let mut conn = self.conn();
        // 早期 return では tx の drop でロールバックされる（set_segment_speaker と同じ）。
        let tx = conn.transaction()?;
        refuse_while_busy(&tx, recording_id)?;
        let current: String = tx
            .query_row(
                "SELECT text FROM segments WHERE recording_id = ?1 AND idx = ?2",
                params![recording_id, idx],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| crate::error::CoreError::Db("error.segment.not_found".to_string()))?;
        if current == text {
            return Ok(false);
        }

        tx.execute(
            "UPDATE segments SET text = ?3 WHERE recording_id = ?1 AND idx = ?2",
            params![recording_id, idx, text],
        )?;
        // A translation of the old text goes unless another line still has it (ADR-0062).
        super::segment_translation::prune(&tx, recording_id)?;
        // 本文は replace_transcript と同じく、全発言を idx 順に `\n` でつないだもの。
        let body = {
            let mut stmt =
                tx.prepare("SELECT text FROM segments WHERE recording_id = ?1 ORDER BY idx")?;
            let texts = stmt
                .query_map(params![recording_id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            texts.join("\n")
        };
        tx.execute(
            "UPDATE rec_fts SET body = ?2 WHERE recording_id = ?1",
            params![recording_id, body],
        )?;
        tx.execute(
            "UPDATE summaries SET stale = 1 WHERE recording_id = ?1",
            params![recording_id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// 発言 1 件を、録音にまだ居ない新しい話者へ移す（「別の人にする」・Issue #226）。
    ///
    /// 新しい話者行（id はラベルと同じ番号の `S<n>`。番号は今いる人数の次から、その id が 4 つの表の
    /// どこかで使われているか同じラベルがあれば先へ送る。ラベルは既定ラベルで、自分の行（`self`）か
    /// 「相手N」/「Guest N」のラベルがある録音では「相手N」/「Guest N」、それ以外は「話者N」。
    /// 言語は既存ラベルに合わせ、分からなければ `lang`。表示名なし）を作り、
    /// 発言をその話者へ移し、既存要約を stale にする。会議の自分の発言（`self`）は動かさず、
    /// `error.segment.self_speaker` を返す。
    /// すべて 1 トランザクションで行い、対象の発言が無ければ何も作らない。
    /// ジョブが待ちか実行中のときの扱いは `set_segment_speaker` と同じ。
    /// 作った話者を返す（UI は再取得せずに話者チップへ足す）。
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
        // 会議の自分（マイク）の発言は動かさない。話者の再実行は `self` の発言だけを相手の話者から外すので
        // （`merge::reassign_meeting_speakers`）、S<n> に移したマイクの発言は相手の話者に組み込まれてしまう。
        if current.as_deref() == Some(crate::merge::SELF_SPEAKER_ID) {
            return Err(crate::error::CoreError::Db(
                "error.segment.self_speaker".to_string(),
            ));
        }

        let speaker = add_manual_speaker(&tx, recording_id, None, lang)?;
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
        tx.execute(
            "UPDATE summaries SET stale = 1 WHERE recording_id = ?1",
            params![recording_id],
        )?;
        tx.commit()?;
        Ok(speaker)
    }

    /// 後付け（再）話者分離の結果で話者割当を差し替える（ベスト努力引き継ぎ・ADR-0024）。
    /// `transcript` は既存本文に新 diarization を `merge::assign_speakers` した後のもの（text 不変・
    /// speaker_id のみ変化）。`remap` は新 speaker_id → 引き継ぐ display_name（声紋 cosine で新旧一致した改名）。
    /// speaker_matches（ライブラリ照合）は再計算対象なので消し、既存要約は stale マークする。
    /// 手で話者を直した発言は、選んだ人のまま残す（`speaker_corrections`、ADR-0060）。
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
        // 手の訂正を引き継ぐために、差し替える前の話者を読んでおく（ADR-0060）。
        let before = super::correction::before_rerun(&tx, recording_id)?;
        // 1) segments の speaker_id を更新（text は不変なので rec_fts は触らない）。
        tx.execute(
            "DELETE FROM segments WHERE recording_id = ?1",
            params![recording_id],
        )?;
        insert_segments(&tx, recording_id, transcript)?;
        // 2) speakers を差し替え、remap の display_name を反映（引き継ぎ）。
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
        // 3) 声紋を丸ごと差し替え（旧話者 id の残骸を残さないため一旦全削除）。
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
        // 4) ライブラリ照合は再計算対象なのでリンクを消す（ADR-0018）。ただし会議の自分（`self`）は
        //    mic トラック由来で再分離されない（Issue #102）ので、手で付けたリンクを残す。
        tx.execute(
            "DELETE FROM speaker_matches WHERE recording_id = ?1 AND speaker_id <> ?2",
            params![recording_id, crate::merge::SELF_SPEAKER_ID],
        )?;
        // 5) 手で直した発言を、新しい id の同じ人へ戻す（ADR-0060）。
        super::correction::carry(&tx, recording_id, before)?;
        // 6) 既存要約を stale マーク（元の文字起こし/話者が変わった）。
        tx.execute(
            "UPDATE summaries SET stale = 1 WHERE recording_id = ?1",
            params![recording_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 録音の話者声紋（speaker_id, vector）を読む。後付け再話者分離で旧声紋を取り、
    /// 新話者と cosine マッチして display_name を引き継ぐのに使う（`carry_display_names`）。
    pub fn get_speaker_embeddings(&self, recording_id: &str) -> Result<Vec<(String, Vec<f32>)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT speaker_id, vector FROM speaker_embeddings
             WHERE recording_id = ?1 ORDER BY speaker_id ASC",
        )?;
        let rows = stmt
            .query_map(params![recording_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    blob_to_f32(&r.get::<_, Vec<u8>>(1)?),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 既存 recording に要約を後追加（同一 recording に複数テンプレ可）。挿入した行の id を返す
    /// （「元に戻す」がどの版を消すかを指すため。Issue #287）。
    pub fn save_summary(&self, recording_id: &str, summary: &Summary) -> Result<i64> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let summary_id = insert_summary(&tx, recording_id, summary, false)?;
        tx.commit()?;
        Ok(summary_id)
    }

    /// `save_summary` に、要約の元にした文字起こしを添えて保存する（Issue #309）。
    ///
    /// 同じトランザクションで保存済みの発言（idx・本文・`speaker_id`）を `transcript` と比べ、
    /// 違えば要約を `stale = 1` で入れる。要約の作成中に発言が訂正・移動されても、古い本文から
    /// 作った要約が最新扱いにならない。`transcript` の発言は並び順を idx とみなす（保存時の採番と
    /// 同じ。画面から来た `Segment.idx` が欠けていても誤判定しない）。
    ///
    /// **戻り値は（挿入した行の id, stale か）。**
    pub fn save_summary_for_transcript(
        &self,
        recording_id: &str,
        summary: &Summary,
        transcript: &Transcript,
    ) -> Result<(i64, bool)> {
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
        let summary_id = insert_summary(&tx, recording_id, summary, stale)?;
        tx.commit()?;
        Ok((summary_id, stale))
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
        let mut stmt = conn.prepare(&format!(
            "SELECT r.id, r.title, r.created_at, r.source_type, s.template_id, a.idx, a.text,
                    a.assignee, a.due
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
        let rows = stmt.query_map([], |r| {
            Ok(OpenActionItem {
                recording_id: r.get(0)?,
                recording_title: r.get(1)?,
                recording_created_at: r.get(2)?,
                recording_source_type: source_type_from_str(&r.get::<_, String>(3)?),
                template_id: r.get(4)?,
                index: r.get::<_, i64>(5)? as usize,
                text: r.get(6)?,
                assignee: r.get(7)?,
                due: r.get(8)?,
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

    /// 履歴一覧（created_at 降順）。
    pub fn list_recordings(&self) -> Result<Vec<Recording>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, source_type, title, duration_ms, sample_rate, created_at
             FROM recordings ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_recording)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 履歴一覧を状態つきで返す（created_at 降順・Issue #109）。直近のジョブは作成順で最後の 1 本。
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
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 履歴詳細（Recording + Transcript + 全 Summary）。無ければ `None`。
    pub fn get_recording_detail(&self, recording_id: &str) -> Result<Option<RecordingDetail>> {
        let conn = self.conn();

        // recording 本体（+ language）。無ければ None で早期 return。
        let rec_row = conn
            .query_row(
                // 列 0-5 は recordings（row_to_recording と一致）、列 6 は language（search.rs と同型）。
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

        // segments（idx 昇順で順序保持）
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

        // summaries（古い順）+ それぞれの action_items
        let sum_rows = {
            // stale 列は v5 で追加。open_readonly で未 migrate の旧 DB（MCP リーダー）を読む場合は
            // 列が無いので、存在しなければ `0`（=false）を選ぶ（speakers 表の有無チェックと同思想）。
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
        // 同一 (recording_id, template_id) の要約を再生成すると summaries 表に行が累積する
        // （save_summary は素の INSERT で upsert しない）。エクスポート（Notion/Slack）や MCP に
        // 旧要約が混ざらないよう、ここで template_id ごと最新行に畳む。古い順に走査し、既出
        // template_id は内容を最新で置換（初出位置は保持）— フロント DetailView のメモリ内 dedup と一致させる。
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
                Some(slot) => *slot = summary, // 再生成 → 最新で置換
                None => summaries.push(summary),
            }
        }

        // speakers（話者分離した録音のみ行が存在。無ければ空 Vec でフロントが既定ラベルへ）。
        // open_readonly で v2 DB（speakers 表なし・no-migrate）を開く場合があるため、
        // 表の存在を確認してから読む。表が無ければ空 Vec にフォールバックする。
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

        // 進行中ジョブ（pending|running）。jobs は v5 で追加なので、未 migrate の旧 DB
        // （open_readonly・MCP リーダー）では表が無い → 表の存在を確認してから読む（無ければ None）。
        // 既に保持している conn を渡す（self.active_job_for_recording は self.conn() を再ロックして
        // std Mutex デッドロックになるため使わない）。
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

    /// 録音タイトルを変更する。`title` が None/空白なら NULL（既定の「無題」表示へ戻す）。
    /// recordings.title と rec_fts.title を同一トランザクションで更新し、全文検索の整合を保つ。
    /// （rec_fts.recording_id は UNINDEXED。delete_recording と同様 = で引き当て可能。）
    /// 該当録音が無ければ 0 行更新で no-op（エラーにしない）。
    pub fn rename_recording(&self, recording_id: &str, title: Option<&str>) -> Result<()> {
        let title = title.map(str::trim).filter(|s| !s.is_empty());
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE recordings SET title = ?2 WHERE id = ?1",
            params![recording_id, title],
        )?;
        tx.execute(
            "UPDATE rec_fts SET title = ?2 WHERE recording_id = ?1",
            params![recording_id, title.unwrap_or("")],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 1 件削除（FK CASCADE で segments/summaries/action_items も消える）。
    /// rec_fts は standalone（FK 無関係）なので明示削除が必要。整合のため同一トランザクションで。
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
