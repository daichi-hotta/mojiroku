//! Runs each local model once before the user needs it (ADR-0084).
//!
//! On a Mac this is only Whisper: macOS compiles its programs for the graphics chip at the first run, and
//! with a new bundle ID the first dictation took 10 seconds instead of 2 (ADR-0065).
//!
//! We take it that the graphics driver compiles the programs of a model at their first run and keeps
//! them: on the first PC the first transcript and its minutes took over two minutes, the second ones
//! under one. So the app does it after the download and once after each update, which can bring other
//! programs. A recording, a job, minutes or a dictation end it, and it tries again later. Only Whisper,
//! which runs inside the app, finishes loading first. A transcript would have to wait for that just the same.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use mojiroku_core::models::{self, DiarizationEngine, TranscriptionEngine};
use mojiroku_core::store::SqliteStore;
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

use crate::commands::transcription::{run_local_llm, transcription_helper, SidecarStop};
use crate::commands::{core_err, load_settings, resolve_app_data_dir, resolve_models_dir};
use crate::settings::Settings;

/// Leaves the start of the app alone.
const AFTER_START: Duration = Duration::from_secs(15);
const TRY_AGAIN: Duration = Duration::from_secs(10);
const LOOK_FOR_OTHER_WORK: Duration = Duration::from_millis(250);
const FILE: &str = "first-use.json";
const KEY: &str = "first-use";

#[derive(Default)]
pub(crate) struct FirstUse {
    /// A model has arrived or was chosen.
    look: Notify,
    /// The model that runs now.
    running: Mutex<Option<&'static str>>,
}

impl FirstUse {
    fn set_running(&self, file: Option<&'static str>) {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = file;
    }
}

/// The app quits. A model that is still running has to run again with the next start.
pub(crate) fn cut_off(app: &AppHandle) {
    let Some(state) = app.try_state::<FirstUse>() else {
        return;
    };
    let running = *state.running.lock().unwrap_or_else(PoisonError::into_inner);
    if let (Some(file), Ok(dir)) = (running, resolve_app_data_dir(app)) {
        let path = dir.join(FILE);
        Prepared::load(&path, &app.package_info().version.to_string()).remove(&path, file);
    }
}

/// Does nothing where the task does not run.
pub(crate) fn look_again(app: &AppHandle) {
    if let Some(state) = app.try_state::<FirstUse>() {
        state.look.notify_one();
    }
}

/// The models that ran, or were about to, with this version of the app.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Prepared {
    version: String,
    files: BTreeSet<String>,
}

impl Prepared {
    fn load(path: &Path, version: &str) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|json| serde_json::from_slice::<Self>(&json).ok())
            .filter(|prepared| prepared.version == version)
            .unwrap_or_else(|| Self {
                version: version.to_owned(),
                files: BTreeSet::new(),
            })
    }

    fn add(&mut self, path: &Path, file: &str) {
        self.files.insert(file.to_owned());
        self.save(path);
    }

    fn remove(&mut self, path: &Path, file: &str) {
        self.files.remove(file);
        self.save(path);
    }

    /// Without the file the next start only does it again.
    fn save(&self, path: &Path) {
        let saved = serde_json::to_vec(self)
            .map_err(std::io::Error::from)
            .and_then(|json| std::fs::write(path, json));
        if let Err(e) = saved {
            eprintln!("[first-use] {FILE}: {e}");
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Work {
    Transcription(&'static str),
    Speakers,
    Summary(&'static str),
}

impl Work {
    fn file(self) -> &'static str {
        match self {
            Self::Transcription(file) | Self::Summary(file) => file,
            Self::Speakers => models::NEMOTRON_DIAR_MODEL,
        }
    }

    /// Whether it is a model of whisper.cpp, which is a part of the app.
    fn is_whisper(self) -> bool {
        let Self::Transcription(file) = self else {
            return false;
        };
        models::select_whisper_model(Some(file)).engine == TranscriptionEngine::Whisper
    }
}

/// What the next recording will use, in that order, as far as it is `ready` on the disk. `summary` is
/// the model of the titles, which stay on this PC even when a cloud AI writes the minutes.
fn work(cfg: &Settings, summary: Option<&'static str>, ready: impl Fn(&str) -> bool) -> Vec<Work> {
    let chosen = models::select_whisper_model(Some(&cfg.transcription_model)).file;
    // The live captions always use this one.
    let mut work = vec![Work::Transcription(models::DEFAULT_WHISPER_MODEL)];
    if chosen != models::DEFAULT_WHISPER_MODEL {
        work.push(Work::Transcription(chosen));
    }
    if models::select_diarization_engine(&cfg.diarization_model) == DiarizationEngine::Nemotron {
        work.push(Work::Speakers);
    }
    work.extend(summary.map(Work::Summary));
    work.retain(|work| ready(work.file()));
    work
}

/// Longer than the 512 tokens that llama.cpp computes at once, so that both sizes run.
fn prompt() -> String {
    "これは準備のための文章です。".repeat(100)
}

fn next(app: &AppHandle, prepared: &Prepared) -> Result<Option<Work>, String> {
    let models_dir = resolve_models_dir(app)?;
    let cfg = load_settings(app)?;
    let summary = models::cached_summary_model(
        cfg.requested_local_summary_model(),
        mojiroku_core::hardware::total_memory_bytes(),
        &models_dir,
    );
    let ready =
        |file: &str| crate::model_downloads::cached_snapshot(file, &models_dir).status == "ready";
    Ok(work(&cfg, summary.map(|model| model.file), ready)
        .into_iter()
        .filter(|work| !cfg!(target_os = "macos") || work.is_whisper())
        .find(|work| !prepared.files.contains(work.file())))
}

/// Whether the user waits for something else, or will soon.
fn other_work(app: &AppHandle) -> bool {
    let outside = crate::transcript_translation::Outside::now(app);
    let jobs = app
        .state::<SqliteStore>()
        .list_jobs(&["pending", "running"]);
    outside.meeting || outside.heavy_waits || jobs.is_ok_and(|jobs| !jobs.is_empty())
}

pub(crate) fn spawn(app: AppHandle) {
    app.manage(FirstUse::default());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(AFTER_START).await;
        // Without a graphics card nothing is compiled.
        let card =
            tauri::async_runtime::spawn_blocking(mojiroku_core::first_use::has_graphics_card);
        if !card.await.unwrap_or(false) {
            return;
        }
        let path = match resolve_app_data_dir(&app) {
            Ok(dir) => dir.join(FILE),
            Err(e) => return eprintln!("[first-use] {e}"),
        };
        let mut prepared = Prepared::load(&path, &app.package_info().version.to_string());
        loop {
            match next(&app, &prepared) {
                Ok(Some(_)) if other_work(&app) => tokio::time::sleep(TRY_AGAIN).await,
                // One try for each version, also when it fails: the first real use tells the user. It is
                // written down first, because a fault in the graphics driver can end the app.
                Ok(Some(work)) => {
                    prepared.add(&path, work.file());
                    app.state::<FirstUse>().set_running(Some(work.file()));
                    let result = run(&app, work).await;
                    app.state::<FirstUse>().set_running(None);
                    match result {
                        Some(Ok(())) => {}
                        Some(Err(e)) => eprintln!("[first-use] {}: {e}", work.file()),
                        None => {
                            prepared.remove(&path, work.file());
                            tokio::time::sleep(TRY_AGAIN).await;
                        }
                    }
                }
                Ok(None) => app.state::<FirstUse>().look.notified().await,
                Err(e) => return eprintln!("[first-use] {e}"),
            }
        }
    });
}

/// `None` when it made room for other work.
async fn run(app: &AppHandle, work: Work) -> Option<Result<(), String>> {
    let _permit = crate::commands::try_acquire_heavy_job()?;
    // The user speaks on while a dictation waits, so it must not be refused.
    let _gives_way = crate::commands::gives_way();
    crate::live_translation::unload(app).await;
    let _reserved = app
        .state::<crate::model_downloads::ModelReservations>()
        .reserve(work.file());

    let cancels = mojiroku_core::cancel::Registry::default();
    let ticket = cancels.begin(KEY);
    let model = match resolve_models_dir(app) {
        Ok(dir) => dir.join(work.file()),
        Err(e) => return Some(Err(e)),
    };
    let running = async {
        match work {
            Work::Summary(_) => {
                let running = std::sync::atomic::AtomicBool::new(false);
                let stop = SidecarStop {
                    ticket: &ticket,
                    running: &running,
                };
                let lang = mojiroku_core::lang::Lang::Ja;
                run_local_llm(app, &model, &prompt(), lang, Some(4), Some(&stop))
                    .await
                    .map(drop)
            }
            Work::Transcription(file) => {
                let whisper = models::select_whisper_model(Some(file));
                speech(ticket.flag(), move |helper| {
                    mojiroku_core::first_use::transcribe(whisper, &model, &helper)
                })
                .await
            }
            Work::Speakers => {
                speech(ticket.flag(), move |helper| {
                    mojiroku_core::first_use::tell_speakers_apart(&model, &helper)
                })
                .await
            }
        }
    };
    tokio::pin!(running);
    let mut look = tokio::time::interval(LOOK_FOR_OTHER_WORK);
    // Ends only with the work, so the permit is free only when the memory of the model is, too.
    let result = loop {
        tokio::select! {
            result = &mut running => break result,
            _ = look.tick() => if other_work(app) {
                cancels.cancel(KEY);
            },
        }
    };
    (result.is_ok() || !ticket.is_cancelled()).then_some(result)
}

async fn speech(
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    run: impl FnOnce(PathBuf) -> mojiroku_core::Result<()> + Send + 'static,
) -> Result<(), String> {
    let helper = transcription_helper()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _scope = mojiroku_core::cancel::scope(stop);
        run(helper).map_err(core_err)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMMARY: &str = "Qwen3.5-9B-Q4_K_M.gguf";

    fn files(cfg: &Settings, ready: impl Fn(&str) -> bool) -> Vec<&'static str> {
        let work = work(cfg, Some(SUMMARY), ready);
        work.into_iter().map(Work::file).collect()
    }

    #[test]
    fn the_models_of_the_next_recording_are_prepared_in_its_order() {
        let cfg = Settings::default();
        let speech = [models::DEFAULT_WHISPER_MODEL, models::NEMOTRON_DIAR_MODEL];
        assert_eq!(files(&cfg, |_| true), [speech[0], speech[1], SUMMARY]);
        assert_eq!(files(&cfg, |file| file != SUMMARY), speech);
        assert_eq!(work(&cfg, None, |_| true).len(), 2);
    }

    #[test]
    fn the_settings_decide_which_models_run() {
        let cfg = Settings {
            transcription_model: models::COHERE_MODEL.into(),
            diarization_model: models::DEFAULT_DIAR_SEG_MODEL.into(),
            ..Default::default()
        };
        assert_eq!(
            files(&cfg, |_| true),
            [models::DEFAULT_WHISPER_MODEL, models::COHERE_MODEL, SUMMARY]
        );
    }

    #[test]
    fn only_whisper_is_a_part_of_the_app() {
        assert!(Work::Transcription(models::DEFAULT_WHISPER_MODEL).is_whisper());
        assert!(!Work::Transcription(models::COHERE_MODEL).is_whisper());
        assert!(!Work::Speakers.is_whisper());
        assert!(!Work::Summary(SUMMARY).is_whisper());
    }

    #[test]
    fn another_version_prepares_the_models_again() {
        let dir = std::env::temp_dir().join(format!("mojiroku-prepared-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let mut prepared = Prepared::load(&path, "1.0.0");
        assert!(prepared.files.is_empty());
        prepared.add(&path, "a.gguf");
        assert_eq!(Prepared::load(&path, "1.0.0"), prepared);
        assert!(Prepared::load(&path, "1.0.1").files.is_empty());
        prepared.remove(&path, "a.gguf");
        assert!(Prepared::load(&path, "1.0.0").files.is_empty());
        std::fs::write(&path, "broken").unwrap();
        assert!(Prepared::load(&path, "1.0.0").files.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
