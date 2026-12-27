//! Translates the saved transcript of a recording in a job of the queue (ADR-0062). Each answer
//! is saved when it arrives, so a stopped or failed run keeps the finished lines and the next run
//! translates only what is missing. Nothing here logs or returns transcript or translation text.
use std::path::Path;
use std::sync::{atomic::AtomicBool, atomic::Ordering, Arc};
use std::time::Duration;

use mojiroku_core::store::{Job, SqliteStore};
use tauri::{AppHandle, Manager};
use tauri_plugin_shell::{process::Command, ShellExt};
use tokio_util::sync::CancellationToken;

use crate::jobs::{JOB_CANCELED, JOB_YIELDED};
use crate::{line_translation::run_lines, live_translation::PromptFile};

const FAILED: &str = "error.translation.failed";
const MODEL_MISSING: &str = "error.translation.model_missing";
/// Longest wait for the next answer, the loading of the model included.
const IDLE: Duration = Duration::from_secs(120);
const CHECK_EVERY: Duration = Duration::from_millis(250);

fn failed<E>(_: E) -> String {
    FAILED.into()
}

/// Why a running translation must end now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum StopReason {
    /// The user pressed Stop.
    Canceled,
    /// The recording was deleted, and its jobs with it.
    Deleted,
    /// Other work is in the way (`must_give_way`); the job goes back to `pending`.
    GiveWay,
}

impl StopReason {
    /// Stop and Delete end the job as `canceled`. The finished lines stay in every case.
    fn error(self) -> String {
        match self {
            Self::Canceled | Self::Deleted => JOB_CANCELED.into(),
            Self::GiveWay => JOB_YIELDED.into(),
        }
    }
}

/// The work outside the store that a translation gives way to (ADR-0062).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Outside {
    /// A meeting is being recorded.
    pub meeting: bool,
    /// A caller such as a summary waits for the heavy-job permit.
    pub heavy_waits: bool,
}

impl Outside {
    pub(crate) fn now(app: &AppHandle) -> Self {
        let live = app.state::<crate::live_stt::LiveSttState>();
        Self {
            meeting: crate::live_stt::session_id(&live).is_some(),
            heavy_waits: crate::commands::heavy_job_waits(),
        }
    }
}

/// Whether a translation must wait or give way now: for `outside` work or for a pending job of
/// another kind. A database error is no reason.
pub(crate) fn must_give_way(store: &SqliteStore, outside: Outside) -> bool {
    outside.meeting || outside.heavy_waits || store.other_job_waits().unwrap_or(false)
}

/// The reason to end `job` now, if any. Stop and Delete win over giving way. A database error is
/// no reason: the run goes on.
pub(crate) fn stop_reason(
    store: &SqliteStore,
    job: &Job,
    cancel: &AtomicBool,
    outside: Outside,
) -> Option<StopReason> {
    if cancel.load(Ordering::Relaxed) {
        return Some(StopReason::Canceled);
    }
    let found = store.translation_job(&job.recording_id, &job.params.lang);
    if found.is_ok_and(|found| found.is_none_or(|j| j.id != job.id)) {
        return Some(StopReason::Deleted);
    }
    must_give_way(store, outside).then_some(StopReason::GiveWay)
}

/// The job for `TRANSLATE_JOB_KIND`, run by `run_one_job` while it holds the heavy-job permit.
/// Ends with `JOB_YIELDED` when it gives way to other work.
pub(crate) async fn run(app: &AppHandle, job: &Job, cancel: Arc<AtomicBool>) -> Result<(), String> {
    let models_dir = crate::commands::resolve_models_dir(app)?;
    let file = mojiroku_core::models::TRANSLATION_MODEL_FILE;
    // The model is complete before the job is queued; the job never downloads it.
    if crate::model_downloads::cached_snapshot(file, &models_dir).status != "ready" {
        return Err(MODEL_MISSING.into());
    }
    let command = app.shell().sidecar("mojiroku-llm").map_err(failed)?;
    let state = app.state::<SqliteStore>();
    let store = state.inner();
    let report = crate::commands::job_progress_callback(
        app.clone(),
        job.id.clone(),
        job.recording_id.clone(),
        job.kind.clone(),
    );
    translate(
        store,
        job,
        command,
        &models_dir.join(file),
        || stop_reason(store, job, &cancel, Outside::now(app)),
        // `move`: the reporter is not `Sync`, and the worker future must stay `Send`.
        move |done, total| report("translate", done, Some(total)),
    )
    .await
}

/// Translates the lines of `job.recording_id` without a translation into `job.params.lang` with
/// one run of `command --translate-lines`. `check` is asked before the sidecar starts, before
/// each save and every 250 ms. `progress(done, total)` counts saved translations.
pub(crate) async fn translate(
    store: &SqliteStore,
    job: &Job,
    command: Command,
    model: &Path,
    check: impl Fn() -> Option<StopReason>,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let (id, target) = (job.recording_id.as_str(), job.params.lang.as_str());
    let lines = store.untranslated_lines(id, target).map_err(failed)?;
    if lines.is_empty() {
        return Ok(());
    }
    let mut done = store
        .list_segment_translations(id, target)
        .map_err(failed)?
        .len() as u64;
    let total = done + lines.len() as u64;
    let file =
        PromptFile::create(&serde_json::to_string(&lines).map_err(failed)?).map_err(failed)?;
    if let Some(reason) = check() {
        return Err(reason.error());
    }
    progress(done, total);
    let command = command.args([
        "--translate-lines".to_string(),
        model.to_string_lossy().into_owned(),
        file.0.to_string_lossy().into_owned(),
        target.to_string(),
        "--no-think".into(),
    ]);
    let token = CancellationToken::new();
    let run = async {
        let result = run_lines(command, lines.len(), IDLE, &token, |index, answer| {
            // An answer that arrives after Stop is not saved, even before the next check.
            if let Some(reason) = check() {
                return Err(reason.error());
            }
            // A failed line is not stored; the next run tries it again.
            let Ok(translation) = answer else {
                return Ok(());
            };
            match store.save_segment_translation(id, target, &lines[index], &translation) {
                Ok(true) => {
                    done += 1;
                    progress(done, total);
                    Ok(())
                }
                // The line was corrected during the run.
                Ok(false) => Ok(()),
                Err(e) => Err(failed(e)),
            }
        })
        .await;
        token.cancel();
        result
    };
    let watch = async {
        loop {
            tokio::select! {
                _ = token.cancelled() => return None,
                _ = tokio::time::sleep(CHECK_EVERY) => {}
            }
            if let Some(reason) = check() {
                token.cancel();
                return Some(reason);
            }
        }
    };
    match tokio::join!(run, watch) {
        (Ok(()), _) => Ok(()),
        (Err(_), Some(reason)) => Err(reason.error()),
        (Err(error), None) if error == "translation.cancelled" => Err(FAILED.into()),
        (Err(error), None) => Err(error),
    }
}

// The sidecar of the tests is a shell script.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use mojiroku_core::store::{JobParams, TRANSLATE_JOB_KIND};
    use std::sync::OnceLock;
    use std::time::Instant;

    fn from_json<T: serde::de::DeserializeOwned>(json: &str) -> T {
        serde_json::from_str(json).unwrap()
    }

    /// A store with the recording `r`, its three lines and a running translation job into English.
    fn store_and_job() -> (SqliteStore, Job) {
        let store = SqliteStore::open_in_memory().unwrap();
        let rec = r#"{"id":"r","source_type":"file","title":null,"duration_ms":0,
            "sample_rate":16000,"created_at":"2026-12-22T00:00:00Z"}"#;
        let transcript = r#"{"language":"ja","segments":[
            {"start_ms":0,"end_ms":900,"text":"はい","speaker_id":null},
            {"start_ms":1000,"end_ms":1900,"text":"議題","speaker_id":null},
            {"start_ms":2000,"end_ms":2900,"text":"以上","speaker_id":null}]}"#;
        let (rec, transcript) = (from_json(rec), from_json(transcript));
        store.save_recording(&rec, &transcript, &[]).unwrap();
        let params: JobParams = from_json(r#"{"lang":"en"}"#);
        store
            .enqueue_job("j", "r", TRANSLATE_JOB_KIND, &params)
            .unwrap();
        store.set_job_running("j").unwrap();
        let job = store.translation_job("r", "en").unwrap().unwrap();
        (store, job)
    }

    fn saved(store: &SqliteStore) -> Vec<String> {
        let rows = store.list_segment_translations("r", "en").unwrap();
        rows.into_iter().map(|t| t.source_text).collect()
    }

    /// Runs `script` as the sidecar ($2 is the file of lines). `on_progress` sees each report.
    async fn run_script(
        store: &SqliteStore,
        job: &Job,
        cancel: &AtomicBool,
        script: &str,
        on_progress: impl FnMut(u64, u64),
    ) -> Result<(), String> {
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_shell::init())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let command = app.shell().command("/bin/sh").args(["-c", script]);
        let check = || stop_reason(store, job, cancel, Outside::default());
        let run = translate(store, job, command, Path::new("m.gguf"), check, on_progress);
        tokio::time::timeout(Duration::from_secs(5), run)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn each_line_is_saved_at_once_and_a_failed_line_is_skipped() {
        let (store, job) = store_and_job();
        let script = r#"grep -qF '{"text":"議題","before":["はい"]}' "$2" || exit 3
echo '{"index":0,"text":"Yes"}'; sleep 0.1
echo '{"index":1,"error":"failed"}'; sleep 0.1
echo '{"index":2,"text":"That is all"}'"#;
        let (no_stop, mut reports) = (AtomicBool::new(false), Vec::new());
        let result = run_script(&store, &job, &no_stop, script, |d, t| {
            // A finished line is in the database before the next answer is read.
            assert_eq!(saved(&store).len() as u64, d);
            reports.push((d, t));
        })
        .await;
        assert_eq!((result, reports), (Ok(()), vec![(0, 3), (1, 3), (2, 3)]));
        assert_eq!(saved(&store), vec!["はい", "以上"]);
        // The next run goes on with the missing line; a run where every line fails is done.
        let mut reports = Vec::new();
        let script = r#"echo '{"index":0,"error":"failed"}'"#;
        let result = run_script(&store, &job, &no_stop, script, |d, t| reports.push((d, t))).await;
        assert_eq!((result, reports), (Ok(()), vec![(2, 3)]));
        let result = run_script(&store, &job, &no_stop, "exit 1", |_, _| {}).await;
        assert_eq!(result.unwrap_err(), FAILED);
    }

    /// Calls `stop` after the first saved line; the sidecar would go on for 30 s. Line 1 arrives
    /// 0.1 s later, before the next 250 ms check.
    async fn stop_after_first_line(stop: impl Fn(&SqliteStore, &AtomicBool)) -> SqliteStore {
        stop_after_first_line_with(JOB_CANCELED, stop).await.0
    }

    /// `stop_after_first_line`, ending with `error`. Also returns the job.
    async fn stop_after_first_line_with(
        error: &str,
        stop: impl Fn(&SqliteStore, &AtomicBool),
    ) -> (SqliteStore, Job) {
        let (store, job) = store_and_job();
        let (cancel, stopped) = (AtomicBool::new(false), OnceLock::new());
        let script = r#"echo '{"index":0,"text":"Yes"}'; sleep 0.1
echo '{"index":1,"text":"Agenda"}'; exec sleep 30"#;
        let result = run_script(&store, &job, &cancel, script, |d, _| {
            if d == 1 {
                stop(&store, &cancel);
                stopped.set(Instant::now()).unwrap();
            }
        })
        .await;
        assert_eq!(result.unwrap_err(), error);
        assert!(stopped.get().unwrap().elapsed() < Duration::from_secs(1));
        (store, job)
    }

    fn enqueue_other(store: &SqliteStore) {
        let params: JobParams = from_json(r#"{"lang":"ja"}"#);
        store.enqueue_job("t", "r", "transcribe", &params).unwrap();
    }

    #[test]
    fn each_reason_to_give_way_and_stop_and_delete_win_over_it() {
        let (store, job) = store_and_job();
        let (no_stop, stop) = (AtomicBool::new(false), AtomicBool::new(true));
        let none = Outside::default();
        let meeting = Outside {
            meeting: true,
            ..none
        };
        let heavy = Outside {
            heavy_waits: true,
            ..none
        };
        assert_eq!(stop_reason(&store, &job, &no_stop, none), None);
        for outside in [meeting, heavy] {
            assert_eq!(
                stop_reason(&store, &job, &no_stop, outside),
                Some(StopReason::GiveWay)
            );
        }
        // Another translation is no reason to give way.
        let params: JobParams = from_json(r#"{"lang":"ja"}"#);
        store
            .enqueue_job("j2", "r", TRANSLATE_JOB_KIND, &params)
            .unwrap();
        assert_eq!(stop_reason(&store, &job, &no_stop, none), None);
        enqueue_other(&store);
        let reason = stop_reason(&store, &job, &no_stop, none);
        assert_eq!(reason, Some(StopReason::GiveWay));
        let reason = stop_reason(&store, &job, &stop, meeting);
        assert_eq!(reason, Some(StopReason::Canceled));
        store.delete_recording("r").unwrap();
        let reason = stop_reason(&store, &job, &no_stop, heavy);
        assert_eq!(reason, Some(StopReason::Deleted));
    }

    #[tokio::test]
    async fn a_run_gives_way_after_the_first_line_and_the_next_run_goes_on() {
        let (store, job) = stop_after_first_line_with(JOB_YIELDED, |s, _| enqueue_other(s)).await;
        assert_eq!(saved(&store), vec!["はい"]);
        store.cancel_job("t").unwrap();
        // Only the two missing lines are sent again.
        let script = r#"grep -qF '"text":"はい"' "$2" && exit 3
echo '{"index":0,"text":"Agenda"}'; echo '{"index":1,"text":"That is all"}'"#;
        let mut reports = Vec::new();
        let no_stop = AtomicBool::new(false);
        let result = run_script(&store, &job, &no_stop, script, |d, t| reports.push((d, t))).await;
        assert_eq!((result, reports), (Ok(()), vec![(1, 3), (2, 3), (3, 3)]));
    }

    #[tokio::test]
    async fn stop_ends_the_sidecar_and_keeps_the_finished_lines() {
        let store = stop_after_first_line(|_, cancel| cancel.store(true, Ordering::Relaxed)).await;
        assert_eq!(saved(&store), vec!["はい"]);
    }

    #[tokio::test]
    async fn deleting_the_recording_ends_the_run_without_rows() {
        let store = stop_after_first_line(|store, _| store.delete_recording("r").unwrap()).await;
        assert!(saved(&store).is_empty());
    }
}
