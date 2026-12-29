//! Persistent job queue operations (ADR-0024).
//!
//! Save the recording before enqueueing heavy work on stop or import.
use super::*;

/// Read a Job using the column order below.
fn row_to_job(r: &rusqlite::Row) -> rusqlite::Result<Job> {
    let params_json: String = r.get(4)?;
    let params: JobParams = serde_json::from_str(&params_json).unwrap_or(JobParams {
        diarize: false,
        stt_lang: None,
        transcription_model: String::new(),
        diarization_model: String::new(),
        auto_name: false,
        terms: Vec::new(),
        lang: "ja".to_string(),
    });
    Ok(Job {
        id: r.get(0)?,
        recording_id: r.get(1)?,
        kind: r.get(2)?,
        status: r.get(3)?,
        params,
        stage: r.get(5)?,
        error: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

/// Shared column order for row_to_job.
const SELECT_COLS: &str =
    "id, recording_id, kind, status, params, stage, error, created_at, updated_at";

/// Generate a title after transcription without changing recording status (Issue #4).
pub const TITLE_JOB_KIND: &str = "title";

/// Transcript translation (ADR-0062).
pub const TRANSLATE_JOB_KIND: &str = "translate";

/// Exclude these background jobs from recording status in job, recording and app list queries.
pub const BACKGROUND_JOB_KINDS: [&str; 2] = [TITLE_JOB_KIND, TRANSLATE_JOB_KIND];

/// Build a kind exclusion for a column such as kind or j.kind.
pub(super) fn not_background_kind(column: &str) -> String {
    let kinds = BACKGROUND_JOB_KINDS.map(|k| format!("'{k}'")).join(", ");
    format!("{column} NOT IN ({kinds})")
}

/// Reuse the caller's connection. Taking the same mutex again in get_recording_detail deadlocks.
pub(super) fn active_job_row(conn: &Connection, recording_id: &str) -> Result<Option<Job>> {
    let job = conn
        .query_row(
            &format!(
                "SELECT {SELECT_COLS} FROM jobs
                 WHERE recording_id = ?1 AND status IN ('pending', 'running')
                   AND {}
                 ORDER BY updated_at DESC, id ASC LIMIT 1",
                not_background_kind("kind")
            ),
            params![recording_id],
            row_to_job,
        )
        .optional()?;
    Ok(job)
}

impl SqliteStore {
    /// Enqueue a pending job.
    pub fn enqueue_job(
        &self,
        id: &str,
        recording_id: &str,
        kind: &str,
        params: &JobParams,
    ) -> Result<()> {
        let params_json =
            serde_json::to_string(params).map_err(|e| CoreError::Db(e.to_string()))?;
        let conn = self.conn();
        conn.execute(
            "INSERT INTO jobs (id, recording_id, kind, status, params)
             VALUES (?1, ?2, ?3, 'pending', ?4)",
            params![id, recording_id, kind, params_json],
        )?;
        Ok(())
    }

    /// Fetch the next pending job in queue order, if any.
    pub fn next_pending_job(&self) -> Result<Option<Job>> {
        let conn = self.conn();
        let job = conn
            .query_row(
                &format!(
                    "SELECT {SELECT_COLS} FROM jobs
                     WHERE status = 'pending'
                     ORDER BY kind = '{TRANSLATE_JOB_KIND}' ASC, created_at ASC, rowid ASC LIMIT 1"
                ),
                [],
                row_to_job,
            )
            .optional()?;
        Ok(job)
    }

    /// Return a running job to pending while preserving its creation time.
    pub fn requeue_job(&self, id: &str) -> Result<bool> {
        let conn = self.conn();
        let n = conn.execute(
            "UPDATE jobs SET status = 'pending', updated_at = datetime('now')
             WHERE id = ?1 AND status = 'running'",
            params![id],
        )?;
        Ok(n > 0)
    }

    /// Check for pending work other than translation.
    pub fn other_job_waits(&self) -> Result<bool> {
        let conn = self.conn();
        let waits = conn.query_row(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM jobs
                 WHERE status = 'pending' AND kind <> '{TRANSLATE_JOB_KIND}')"
            ),
            [],
            |r| r.get(0),
        )?;
        Ok(waits)
    }

    /// Find pending or running translation for this recording and language.
    pub fn translation_job(&self, recording_id: &str, target: &str) -> Result<Option<Job>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SELECT_COLS} FROM jobs
             WHERE recording_id = ?1 AND kind = '{TRANSLATE_JOB_KIND}'
               AND status IN ('pending', 'running')
             ORDER BY created_at ASC, rowid ASC"
        ))?;
        let jobs = stmt
            .query_map(params![recording_id], row_to_job)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(jobs.into_iter().find(|j| j.params.lang == target))
    }

    /// Find pending or running work on this recording.
    pub fn active_job_for_recording(&self, recording_id: &str) -> Result<Option<Job>> {
        let conn = self.conn();
        active_job_row(&conn, recording_id)
    }

    /// Run `f` while no work that uses the audio of this recording waits or runs (Issue #626).
    ///
    /// The connection is held until `f` ends, so no job can be queued or started meanwhile.
    /// `f` must not use the store.
    pub fn with_unused_audio<T>(&self, recording_id: &str, f: impl FnOnce() -> T) -> Result<T> {
        let conn = self.conn();
        let known: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM recordings WHERE id = ?1)",
            params![recording_id],
            |r| r.get(0),
        )?;
        if !known {
            return Err(CoreError::Db("error.recording.not_found".into()));
        }
        if active_job_row(&conn, recording_id)?.is_some() {
            return Err(CoreError::Db("error.recording.audio_busy".into()));
        }
        Ok(f())
    }

    /// List jobs matching statuses, most recently updated first.
    pub fn list_jobs(&self, statuses: &[&str]) -> Result<Vec<Job>> {
        if statuses.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn();
        // Bind one placeholder per status.
        let placeholders = vec!["?"; statuses.len()].join(", ");
        let mut stmt = conn.prepare(&format!(
            "SELECT {SELECT_COLS} FROM jobs
             WHERE status IN ({placeholders}) ORDER BY updated_at DESC, id ASC"
        ))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(statuses), row_to_job)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Move a pending job to running.
    pub fn set_job_running(&self, id: &str) -> Result<bool> {
        let conn = self.conn();
        let n = conn.execute(
            "UPDATE jobs SET status = 'running', updated_at = datetime('now')
             WHERE id = ?1 AND status = 'pending'",
            params![id],
        )?;
        Ok(n > 0)
    }

    /// Record the display stage without changing status.
    pub fn set_job_stage(&self, id: &str, stage: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE jobs SET stage = ?2, updated_at = datetime('now') WHERE id = ?1",
            params![id, stage],
        )?;
        Ok(())
    }

    /// Record success.
    pub fn set_job_done(&self, id: &str) -> Result<()> {
        self.update_job_status(id, "done", None, None)
    }

    /// Save the failure message key.
    pub fn set_job_failed(&self, id: &str, error: &str) -> Result<()> {
        self.update_job_status(id, "failed", Some(error), None)
    }

    /// Mark interrupted running work canceled.
    pub fn set_job_canceled(&self, id: &str) -> Result<()> {
        self.update_job_status(id, "canceled", None, None)
    }

    /// Cancel pending work only.
    pub fn cancel_job(&self, id: &str) -> Result<bool> {
        let conn = self.conn();
        let n = conn.execute(
            "UPDATE jobs SET status = 'canceled', updated_at = datetime('now')
             WHERE id = ?1 AND status = 'pending'",
            params![id],
        )?;
        Ok(n > 0)
    }

    /// Recover interrupted jobs at process startup.
    pub fn requeue_running_jobs(&self) -> Result<usize> {
        let conn = self.conn();
        let n = conn.execute(
            "UPDATE jobs SET status = 'pending', stage = NULL, updated_at = datetime('now')
             WHERE status = 'running'",
            [],
        )?;
        Ok(n)
    }

    /// Update status and optional error or stage.
    fn update_job_status(
        &self,
        id: &str,
        status: &str,
        error: Option<&str>,
        stage: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE jobs SET status = ?2, error = ?3, stage = COALESCE(?4, stage),
                             updated_at = datetime('now')
             WHERE id = ?1",
            params![id, status, error, stage],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::{Recording, SourceType};

    fn rec(id: &str) -> Recording {
        Recording {
            id: id.to_string(),
            source_type: SourceType::Mic,
            title: Some("録音".into()),
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-07-07T10:00:00Z".into(),
        }
    }

    fn params() -> JobParams {
        JobParams {
            diarize: true,
            stt_lang: Some("ja".into()),
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
            lang: "ja".into(),
        }
    }

    #[test]
    fn audio_is_in_use_while_a_job_that_reads_it_waits_or_runs() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        let used = |id: &str| s.with_unused_audio(id, || ()).map_err(|e| e.to_string());
        assert!(used("r2").unwrap_err().contains("not_found"));
        s.enqueue_job("t", "r1", TITLE_JOB_KIND, &params()).unwrap();
        s.enqueue_job("l", "r1", TRANSLATE_JOB_KIND, &params())
            .unwrap();
        assert_eq!(used("r1"), Ok(()));
        s.enqueue_job("j", "r1", "transcribe", &params()).unwrap();
        assert!(used("r1").unwrap_err().contains("audio_busy"));
        assert!(s.set_job_running("j").unwrap());
        assert!(used("r1").unwrap_err().contains("audio_busy"));
        s.set_job_done("j").unwrap();
        assert_eq!(used("r1"), Ok(()));
    }

    #[test]
    fn enqueue_and_next_pending_fifo() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.insert_recording_only(&rec("r2")).unwrap();
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        s.enqueue_job("j2", "r2", "diarize", &params()).unwrap();
        // Take the first by creation time and, within one second, by the order they were added.
        let j = s.next_pending_job().unwrap().unwrap();
        assert_eq!(j.id, "j1");
        assert_eq!(j.kind, "transcribe");
        assert!(j.params.diarize);
        assert_eq!(j.params.lang, "ja");
    }

    #[test]
    fn jobs_of_one_second_run_in_the_order_they_were_added() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        for id in ["c", "a", "b"] {
            s.enqueue_job(id, "r1", "transcribe", &params()).unwrap();
        }
        let sql = "UPDATE jobs SET created_at = '2026-07-07 10:00:00'";
        s.conn().execute(sql, []).unwrap();
        for id in ["c", "a", "b"] {
            assert_eq!(s.next_pending_job().unwrap().unwrap().id, id);
            s.set_job_running(id).unwrap();
        }
    }

    fn translate_params(lang: &str) -> JobParams {
        JobParams {
            lang: lang.into(),
            ..params()
        }
    }

    #[test]
    fn translation_waits_behind_every_other_kind() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.insert_recording_only(&rec("r2")).unwrap();
        // Prioritize new transcription over older translation.
        s.enqueue_job("a-tr", "r1", TRANSLATE_JOB_KIND, &translate_params("en"))
            .unwrap();
        s.conn()
            .execute(
                "UPDATE jobs SET created_at = datetime('now', '-1 hour') WHERE id = 'a-tr'",
                [],
            )
            .unwrap();
        s.enqueue_job("b-tr", "r2", TRANSLATE_JOB_KIND, &translate_params("en"))
            .unwrap();
        s.enqueue_job("z-st", "r2", "transcribe", &params())
            .unwrap();
        assert_eq!(s.next_pending_job().unwrap().unwrap().id, "z-st");
        // Run translations oldest first once other work finishes.
        s.set_job_running("z-st").unwrap();
        assert_eq!(s.next_pending_job().unwrap().unwrap().id, "a-tr");
    }

    #[test]
    fn requeue_job_keeps_created_at_and_stage() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.enqueue_job("t1", "r1", TRANSLATE_JOB_KIND, &translate_params("en"))
            .unwrap();
        // Leave pending jobs alone.
        assert!(!s.requeue_job("t1").unwrap());
        s.set_job_running("t1").unwrap();
        s.set_job_stage("t1", "translate").unwrap();
        let created = s.list_jobs(&["running"]).unwrap()[0].created_at.clone();
        assert!(s.requeue_job("t1").unwrap());
        let j = s.next_pending_job().unwrap().unwrap();
        assert_eq!(j.status, "pending");
        assert_eq!(j.stage.as_deref(), Some("translate"));
        assert_eq!(j.created_at, created);
        // Leave finished jobs alone.
        s.set_job_done("t1").unwrap();
        assert!(!s.requeue_job("t1").unwrap());
        assert_eq!(s.list_jobs(&["done"]).unwrap().len(), 1);
    }

    #[test]
    fn only_a_pending_job_starts() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        // Canceled after selection but before starting.
        assert_eq!(s.next_pending_job().unwrap().unwrap().id, "j1");
        assert!(s.cancel_job("j1").unwrap());
        assert!(!s.set_job_running("j1").unwrap());
        assert_eq!(s.list_jobs(&["canceled"]).unwrap().len(), 1);
        s.enqueue_job("j2", "r1", "transcribe", &params()).unwrap();
        assert!(s.set_job_running("j2").unwrap());
        assert!(!s.set_job_running("j2").unwrap());
        assert!(!s.set_job_running("missing").unwrap());
    }

    #[test]
    fn other_job_waits_ignores_translations() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        assert!(!s.other_job_waits().unwrap());
        s.enqueue_job("t1", "r1", TRANSLATE_JOB_KIND, &translate_params("en"))
            .unwrap();
        assert!(!s.other_job_waits().unwrap());
        s.enqueue_job("j1", "r1", "diarize", &params()).unwrap();
        assert!(s.other_job_waits().unwrap());
        // Running jobs no longer wait.
        s.set_job_running("j1").unwrap();
        assert!(!s.other_job_waits().unwrap());
    }

    #[test]
    fn translation_job_matches_recording_language_and_state() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.insert_recording_only(&rec("r2")).unwrap();
        s.enqueue_job("t-en", "r1", TRANSLATE_JOB_KIND, &translate_params("en"))
            .unwrap();
        s.enqueue_job("t-ja", "r1", TRANSLATE_JOB_KIND, &translate_params("ja"))
            .unwrap();
        s.enqueue_job("st", "r2", "transcribe", &translate_params("en"))
            .unwrap();
        assert_eq!(s.translation_job("r1", "en").unwrap().unwrap().id, "t-en");
        assert_eq!(s.translation_job("r1", "ja").unwrap().unwrap().id, "t-ja");
        assert!(s.translation_job("r2", "en").unwrap().is_none());
        s.set_job_running("t-en").unwrap();
        assert_eq!(s.translation_job("r1", "en").unwrap().unwrap().id, "t-en");
        s.set_job_failed("t-en", "error.job.boom").unwrap();
        assert!(s.translation_job("r1", "en").unwrap().is_none());
    }

    #[test]
    fn status_transitions_and_stage() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        s.set_job_running("j1").unwrap();
        s.set_job_stage("j1", "transcribe").unwrap();
        // Exclude running jobs from next_pending.
        assert!(s.next_pending_job().unwrap().is_none());
        let active = s.active_job_for_recording("r1").unwrap().unwrap();
        assert_eq!(active.status, "running");
        assert_eq!(active.stage.as_deref(), Some("transcribe"));
        s.set_job_done("j1").unwrap();
        assert!(s.active_job_for_recording("r1").unwrap().is_none());
        // List completed jobs under done.
        assert_eq!(s.list_jobs(&["done"]).unwrap().len(), 1);
    }

    #[test]
    fn failed_records_error() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        s.set_job_running("j1").unwrap();
        s.set_job_failed("j1", "error.job.boom").unwrap();
        let j = s.list_jobs(&["failed"]).unwrap();
        assert_eq!(j.len(), 1);
        assert_eq!(j[0].error.as_deref(), Some("error.job.boom"));
    }

    #[test]
    fn cancel_only_pending() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        assert!(s.cancel_job("j1").unwrap()); // pending → canceled
        assert!(!s.cancel_job("j1").unwrap()); // Already canceled returns false
                                               // Pending cancellation excludes running jobs.
        s.enqueue_job("j2", "r1", "transcribe", &params()).unwrap();
        s.set_job_running("j2").unwrap();
        assert!(!s.cancel_job("j2").unwrap());
    }

    #[test]
    fn requeue_running_on_restart() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        s.set_job_running("j1").unwrap();
        s.set_job_stage("j1", "decode").unwrap();
        // Simulate restart by requeueing running work.
        assert_eq!(s.requeue_running_jobs().unwrap(), 1);
        let j = s.next_pending_job().unwrap().unwrap();
        assert_eq!(j.id, "j1");
        assert!(j.stage.is_none());
    }

    #[test]
    fn jobs_cascade_on_recording_delete() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        s.delete_recording("r1").unwrap();
        // Recording deletion cascades to jobs.
        assert!(s
            .list_jobs(&["pending", "running", "done", "failed"])
            .unwrap()
            .is_empty());
    }

    #[test]
    fn get_recording_detail_includes_active_job() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        // No jobs means no active_job.
        assert!(s
            .get_recording_detail("r1")
            .unwrap()
            .unwrap()
            .active_job
            .is_none());
        // Include pending work in recording details.
        s.enqueue_job("j1", "r1", "transcribe", &params()).unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.active_job.as_ref().unwrap().id, "j1");
        assert_eq!(d.active_job.as_ref().unwrap().status, "pending");
        // Completed jobs leave the active set.
        s.set_job_running("j1").unwrap();
        s.set_job_done("j1").unwrap();
        assert!(s
            .get_recording_detail("r1")
            .unwrap()
            .unwrap()
            .active_job
            .is_none());
        // Title generation keeps details out of processing state (Issue #4).
        s.enqueue_job("j2", "r1", TITLE_JOB_KIND, &params())
            .unwrap();
        assert!(s
            .get_recording_detail("r1")
            .unwrap()
            .unwrap()
            .active_job
            .is_none());
    }

    #[test]
    fn params_json_roundtrip_with_defaults() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        let p = JobParams {
            diarize: false,
            stt_lang: None,
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
            lang: "en".into(),
        };
        s.enqueue_job("j1", "r1", "diarize", &p).unwrap();
        let j = s.next_pending_job().unwrap().unwrap();
        assert!(!j.params.diarize);
        assert!(j.params.stt_lang.is_none());
        assert_eq!(j.params.lang, "en");
    }

    #[test]
    fn old_jobs_default_to_turbo_and_new_jobs_keep_their_model() {
        use crate::models::{select_whisper_model, DEFAULT_WHISPER_MODEL, FULL_WHISPER_MODEL};
        let old: JobParams = serde_json::from_str(r#"{"lang":"en"}"#).unwrap();
        assert_eq!(
            select_whisper_model(Some(&old.transcription_model)).file,
            DEFAULT_WHISPER_MODEL
        );
        let store = SqliteStore::open_in_memory().unwrap();
        store.insert_recording_only(&rec("model-test")).unwrap();
        let mut chosen = old;
        chosen.transcription_model = FULL_WHISPER_MODEL.to_string();
        store
            .enqueue_job("model-job", "model-test", "transcribe", &chosen)
            .unwrap();
        store.set_job_running("model-job").unwrap();
        store.requeue_running_jobs().unwrap();
        let restored = store.next_pending_job().unwrap().unwrap();
        assert_eq!(restored.params.transcription_model, FULL_WHISPER_MODEL);
    }
}
