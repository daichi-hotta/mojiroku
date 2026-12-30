//! Application-owned model preparation. Views subscribe; they never own the transfer.
use mojiroku_core::models;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Serialize)]
pub(crate) struct DownloadSnapshot {
    pub file: String,
    pub size_bytes: u64,
    pub downloaded_bytes: u64,
    pub status: String,
    pub error: Option<String>,
}

type DownloadResult = Option<Result<PathBuf, String>>;
struct Transfer {
    snapshot: DownloadSnapshot,
    result: watch::Sender<DownloadResult>,
}
#[derive(Default)]
pub(crate) struct ModelDownloadsState {
    transfers: Arc<Mutex<HashMap<String, Transfer>>>,
}

impl ModelDownloadsState {
    fn reserve(
        &self,
        snapshot: DownloadSnapshot,
    ) -> (
        watch::Receiver<DownloadResult>,
        Option<watch::Sender<DownloadResult>>,
    ) {
        let mut transfers = self.transfers.lock().unwrap();
        if let Some(transfer) = transfers.get(&snapshot.file) {
            if transfer.result.borrow().is_none() {
                return (transfer.result.subscribe(), None);
            }
        }
        let (sender, receiver) = watch::channel(None);
        transfers.insert(
            snapshot.file.clone(),
            Transfer {
                snapshot,
                result: sender.clone(),
            },
        );
        (receiver, Some(sender))
    }
}

fn catalog_size(file: &str) -> Option<u64> {
    if file == models::TRANSLATION_MODEL_FILE {
        return Some(models::TRANSLATION_MODEL_BYTES);
    }
    if file == models::DEFAULT_VAD_MODEL {
        return Some(models::VAD_MODEL_BYTES);
    }
    if file == models::NEMOTRON_DIAR_MODEL {
        return Some(models::NEMOTRON_DIAR_MODEL_BYTES);
    }
    models::WHISPER_MODELS
        .iter()
        .find(|m| m.file == file)
        .map(|m| m.size_bytes)
        .or_else(|| {
            models::SUMMARY_MODELS
                .iter()
                .find(|m| m.file == file && m.adopted)
                .map(|m| m.size_bytes)
        })
}
/// Where a catalog file other than the translation model comes from.
fn model_url(file: &str) -> String {
    if file == models::DEFAULT_VAD_MODEL {
        models::vad_model_url(file)
    } else if file == models::NEMOTRON_DIAR_MODEL {
        models::nemotron_diar_url()
    } else if models::WHISPER_MODELS.iter().any(|m| m.file == file) {
        models::whisper_model_url(file)
    } else {
        models::summary_model_url(file)
    }
}
fn catalog() -> Vec<&'static str> {
    models::WHISPER_MODELS
        .iter()
        .map(|m| m.file)
        .chain(
            models::SUMMARY_MODELS
                .iter()
                .filter(|m| m.adopted)
                .map(|m| m.file),
        )
        .chain([
            models::TRANSLATION_MODEL_FILE,
            models::DEFAULT_VAD_MODEL,
            models::NEMOTRON_DIAR_MODEL,
        ])
        .collect()
}
pub(crate) fn cached_snapshot(file: &str, models_dir: &std::path::Path) -> DownloadSnapshot {
    let size = catalog_size(file).unwrap_or(0);
    let ready =
        std::fs::metadata(models_dir.join(file)).is_ok_and(|m| m.is_file() && m.len() == size);
    let partial = std::fs::metadata(models_dir.join(file).with_extension("part"))
        .map(|m| m.len().min(size))
        .unwrap_or(0);
    DownloadSnapshot {
        file: file.into(),
        size_bytes: size,
        downloaded_bytes: if ready { size } else { partial },
        status: if ready { "ready" } else { "missing" }.into(),
        error: None,
    }
}

#[tauri::command]
pub(crate) fn list_model_downloads(app: AppHandle) -> Result<Vec<DownloadSnapshot>, String> {
    let directory = crate::commands::resolve_models_dir(&app)?;
    let state = app.state::<ModelDownloadsState>();
    let transfers = state.transfers.lock().unwrap();
    Ok(catalog()
        .into_iter()
        .map(|file| {
            // Disk is authoritative once a transfer is no longer active.
            let disk = cached_snapshot(file, &directory);
            transfers
                .get(file)
                .filter(|transfer| {
                    transfer.result.borrow().is_none()
                        || (transfer.snapshot.status == "error" && disk.status != "ready")
                })
                .map(|transfer| transfer.snapshot.clone())
                .unwrap_or(disk)
        })
        .collect())
}

/// Model files that local summaries and titles are waiting for or running with (Issue #225).
/// Both pick their model before they wait for the heavy-job slot, so that file must stay on
/// disk even if Settings switch to another model meanwhile.
#[derive(Default)]
pub(crate) struct ModelReservations(Arc<Mutex<Vec<String>>>);

/// Holds one model file until the summary or title ends (dropped on every return path).
pub(crate) struct ModelReservation {
    list: Arc<Mutex<Vec<String>>>,
    file: String,
}

impl ModelReservations {
    pub(crate) fn reserve(&self, file: impl Into<String>) -> ModelReservation {
        let file = file.into();
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(file.clone());
        ModelReservation {
            list: Arc::clone(&self.0),
            file,
        }
    }

    fn files(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for ModelReservation {
    fn drop(&mut self) {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = list.iter().position(|f| *f == self.file) {
            list.swap_remove(i);
        }
    }
}

/// Files the app needs right now (Issue #225). See `mojiroku_core::models::storage`.
fn models_in_use(
    app: &AppHandle,
    directory: &std::path::Path,
) -> Result<std::collections::BTreeSet<&'static str>, String> {
    let cfg = crate::commands::load_settings(app)?;
    let jobs = app
        .state::<mojiroku_core::store::SqliteStore>()
        .list_jobs(&["pending", "running"])
        .map_err(|e| e.to_string())?;
    let meeting_active =
        crate::live_stt::session_id(&app.state::<crate::live_stt::LiveSttState>()).is_some();
    let reserved = app.state::<ModelReservations>().files();
    let model_use = models::ModelUse {
        transcription_model: &cfg.transcription_model,
        summary_model: cfg.requested_local_summary_model(),
        total_memory_bytes: mojiroku_core::hardware::total_memory_bytes(),
        job_transcription_models: jobs
            .iter()
            .map(|job| job.params.transcription_model.as_str())
            .collect(),
        diarization_models: jobs
            .iter()
            // Other jobs carry the setting too, but they never load the model. A transcription may
            // load it even with `diarize` off, because a meeting always gets its speakers.
            .filter(|job| matches!(job.kind.as_str(), "diarize" | "transcribe"))
            .map(|job| job.params.diarization_model.as_str())
            .chain([cfg.diarization_model.as_str()])
            .collect(),
        meeting_active,
        reserved_models: reserved
            .iter()
            .map(String::as_str)
            .chain(job_reserved_model(&jobs))
            .collect(),
    };
    Ok(models::models_in_use(&model_use, directory))
}

/// A translation that waits or runs keeps the translation model on disk (ADR-0062).
fn job_reserved_model(jobs: &[mojiroku_core::store::Job]) -> Option<&'static str> {
    jobs.iter()
        .any(|job| job.kind == mojiroku_core::store::TRANSLATE_JOB_KIND)
        .then_some(models::TRANSLATION_MODEL_FILE)
}

/// Installed models, sizes and whether the app needs them (Settings > Storage).
#[tauri::command]
pub(crate) fn list_stored_models(app: AppHandle) -> Result<Vec<models::StoredModel>, String> {
    let directory = crate::commands::resolve_models_dir(&app)?;
    let in_use = models_in_use(&app, &directory)?;
    Ok(models::list_stored_models(&directory, &in_use))
}

/// Delete one model the app does not need, with its partial download. Returns bytes freed.
/// Refuses a model in use and one whose download is running (`error.model.downloading`).
#[tauri::command(async)]
pub(crate) fn delete_stored_model(app: AppHandle, file: String) -> Result<u64, String> {
    let directory = crate::commands::resolve_models_dir(&app)?;
    let state = app.state::<ModelDownloadsState>();
    // The transfer is reserved before its task takes the core download lock; check both.
    let downloading = state
        .transfers
        .lock()
        .unwrap()
        .get(&file)
        .is_some_and(|transfer| transfer.result.borrow().is_none());
    if downloading {
        return Err(format!("error.model.downloading: {file}"));
    }
    let in_use = models_in_use(&app, &directory)?;
    let freed = models::delete_stored_model(&directory, &file, &in_use)
        .map_err(crate::commands::core_err)?;
    // Views that show download buttons (Settings rows, the translation panel) read this.
    if catalog_size(&file).is_some() {
        let _ = app.emit("model://download", cached_snapshot(&file, &directory));
    }
    Ok(freed)
}

fn start(app: &AppHandle, file: &str) -> Result<watch::Receiver<DownloadResult>, String> {
    let size = catalog_size(file).ok_or("unknown model")?;
    let directory = crate::commands::resolve_models_dir(app)?;
    let state = app.state::<ModelDownloadsState>();
    let mut snapshot = cached_snapshot(file, &directory);
    snapshot.status = "downloading".into();
    let (receiver, sender) = state.reserve(snapshot.clone());
    let Some(sender) = sender else {
        return Ok(receiver);
    };
    let _ = app.emit("model://download", &snapshot);
    let transfers = state.transfers.clone();
    let app = app.clone();
    let file = file.to_owned();
    // The runtime owns this task even if every window or caption stops waiting.
    tauri::async_runtime::spawn(async move {
        let progress_app = app.clone();
        let progress_transfers = transfers.clone();
        let progress_file = file.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let last = Mutex::new(Instant::now() - Duration::from_secs(1));
            let report = |done, total| {
                let mut last = last.lock().unwrap();
                if total != Some(done) && last.elapsed() < Duration::from_millis(100) {
                    return;
                }
                *last = Instant::now();
                let snapshot = {
                    let mut map = progress_transfers.lock().unwrap();
                    let transfer = map.get_mut(&progress_file).unwrap();
                    transfer.snapshot.downloaded_bytes = done;
                    transfer.snapshot.clone()
                };
                let _ = progress_app.emit("model://download", snapshot);
            };
            if progress_file == models::TRANSLATION_MODEL_FILE {
                models::ensure_translation_model(&directory, Some(&report), &|| false)
            } else {
                let url = model_url(&progress_file);
                models::ensure_model(&progress_file, &url, &directory, Some(&report))
            }
            .map_err(crate::commands::core_err)
        })
        .await
        .unwrap_or_else(|e| Err(format!("Model download task failed: {e}")));
        let snapshot = {
            let mut map = transfers.lock().unwrap();
            let transfer = map.get_mut(&file).unwrap();
            match &result {
                Ok(_) => {
                    transfer.snapshot.status = "ready".into();
                    transfer.snapshot.downloaded_bytes = size;
                }
                Err(error) => {
                    transfer.snapshot.status = "error".into();
                    transfer.snapshot.error = Some(error.clone());
                }
            }
            transfer.snapshot.clone()
        };
        // Publish the final snapshot before waking waiters or allowing a retry.
        let _ = app.emit("model://download", snapshot);
        let arrived = result.is_ok();
        sender.send_replace(Some(result));
        if arrived {
            crate::first_use::look_again(&app);
        }
    });
    Ok(receiver)
}

#[tauri::command]
pub(crate) fn start_model_download(app: AppHandle, file: String) -> Result<(), String> {
    start(&app, &file)?;
    if let Some(other) = needed_with(&file, &crate::commands::resolve_models_dir(&app)?) {
        start(&app, other)?;
    }
    Ok(())
}

/// No Whisper model works without the small one that finds the speech. Someone who gets only the
/// large one in Settings would be told that dictation still has no model.
fn needed_with(file: &str, models_dir: &std::path::Path) -> Option<&'static str> {
    let is_transcription = models::WHISPER_MODELS.iter().any(|m| m.file == file);
    let is_missing = cached_snapshot(models::DEFAULT_VAD_MODEL, models_dir).status != "ready";
    (is_transcription && is_missing).then_some(models::DEFAULT_VAD_MODEL)
}

pub(crate) async fn ensure_download(
    app: &AppHandle,
    file: &str,
    cancelled: &CancellationToken,
    progress: impl Fn(u64, Option<u64>),
) -> Result<PathBuf, String> {
    if cancelled.is_cancelled() {
        return Err("translation.cancelled".into());
    }
    let mut receiver = start(app, file)?;
    let mut interval = tokio::time::interval(Duration::from_millis(150));
    loop {
        if cancelled.is_cancelled() {
            return Err("translation.cancelled".into());
        }
        if let Some(result) = receiver.borrow().clone() {
            return result;
        }
        tokio::select! {
            _ = cancelled.cancelled() => return Err("translation.cancelled".into()),
            changed = receiver.changed() => { changed.map_err(|_| "Model download stopped".to_string())?; },
            _ = interval.tick() => {
                let state = app.state::<ModelDownloadsState>();
                let snapshot = state.transfers.lock().unwrap().get(file).map(|t| t.snapshot.clone());
                if let Some(snapshot) = snapshot { progress(snapshot.downloaded_bytes, Some(snapshot.size_bytes)); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot() -> DownloadSnapshot {
        DownloadSnapshot {
            file: "fixture".into(),
            size_bytes: 100,
            downloaded_bytes: 40,
            status: "downloading".into(),
            error: None,
        }
    }
    #[test]
    fn leaving_every_view_does_not_release_transfer_ownership() {
        let state = ModelDownloadsState::default();
        let (first_view, worker) = state.reserve(snapshot());
        let worker = worker.expect("first request owns the worker");
        drop(first_view);
        let (second_view, duplicate_worker) = state.reserve(snapshot());
        assert!(
            duplicate_worker.is_none(),
            "navigation must join the existing worker"
        );
        assert_eq!(
            state.transfers.lock().unwrap()["fixture"]
                .snapshot
                .downloaded_bytes,
            40
        );
        worker.send_replace(Some(Ok(PathBuf::from("model"))));
        assert_eq!(
            second_view.borrow().as_ref().unwrap().as_ref().unwrap(),
            &PathBuf::from("model")
        );
    }
    #[test]
    fn waiting_or_running_translation_keeps_its_model() {
        use mojiroku_core::store::{SqliteStore, TRANSLATE_JOB_KIND};
        let store = SqliteStore::open_in_memory().unwrap();
        let rec = mojiroku_core::schemas::Recording {
            id: "r".into(),
            source_type: mojiroku_core::schemas::SourceType::File,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-22T00:00:00Z".into(),
        };
        store.insert_recording_only(&rec).unwrap();
        let params = mojiroku_core::store::JobParams {
            diarize: false,
            stt_lang: None,
            transcription_model: String::new(),
            lang: "en".into(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
        };
        store
            .enqueue_job("t", "r", TRANSLATE_JOB_KIND, &params)
            .unwrap();
        let in_use = |store: &SqliteStore| {
            let jobs = store.list_jobs(&["pending", "running"]).unwrap();
            let model_use = models::ModelUse {
                reserved_models: job_reserved_model(&jobs).into_iter().collect(),
                ..Default::default()
            };
            models::models_in_use(&model_use, std::path::Path::new("/nonexistent"))
        };
        let refused = models::delete_stored_model(
            std::path::Path::new("/nonexistent"),
            models::TRANSLATION_MODEL_FILE,
            &in_use(&store),
        );
        assert!(crate::commands::core_err(refused.unwrap_err()).starts_with("error.model.in_use"));
        assert!(store.cancel_job("t").unwrap());
        assert!(!in_use(&store).contains(models::TRANSLATION_MODEL_FILE));
    }
    #[test]
    fn failed_transfer_can_be_retried_without_reusing_its_failed_result() {
        let state = ModelDownloadsState::default();
        let (_, first) = state.reserve(snapshot());
        first.unwrap().send_replace(Some(Err("offline".into())));
        let (retry, worker) = state.reserve(snapshot());
        assert!(worker.is_some());
        assert!(retry.borrow().is_none());
    }
    #[test]
    fn only_summary_models_come_from_the_summary_repositories() {
        for file in catalog() {
            if file == models::TRANSLATION_MODEL_FILE {
                continue; // It has its own download.
            }
            let url = model_url(file);
            assert!(url.ends_with(&format!("/{file}")), "{url}");
            let summary = models::SUMMARY_MODELS.iter().any(|m| m.file == file);
            assert_eq!(url == models::summary_model_url(file), summary, "{url}");
        }
    }
    #[test]
    fn a_transcription_model_brings_the_speech_detection_once() {
        let dir = std::env::temp_dir().join(format!("mojiroku-needed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for model in models::WHISPER_MODELS {
            assert_eq!(
                needed_with(model.file, &dir),
                Some(models::DEFAULT_VAD_MODEL)
            );
        }
        assert_eq!(needed_with(models::DEFAULT_SUMMARY_MODEL, &dir), None);
        assert_eq!(needed_with(models::DEFAULT_VAD_MODEL, &dir), None);
        let file = std::fs::File::create(dir.join(models::DEFAULT_VAD_MODEL)).unwrap();
        file.set_len(models::VAD_MODEL_BYTES).unwrap();
        assert_eq!(needed_with(models::DEFAULT_WHISPER_MODEL, &dir), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn download_requests_are_limited_to_the_shipped_catalog() {
        assert!(catalog_size("../../other-file").is_none());
        assert!(catalog_size("not-in-catalog.gguf").is_none());
        // Adopted summary models are downloadable, including the small-tier default (ADR-0044).
        assert_eq!(
            catalog_size(models::DEFAULT_SUMMARY_MODEL),
            Some(2_740_937_888)
        );
        assert_eq!(
            catalog_size(models::TRANSLATION_MODEL_FILE),
            Some(models::TRANSLATION_MODEL_BYTES)
        );
    }
}
