//! Backups of the history in a folder of the user, and recordings brought back from one (ADR-0094).

use super::*;
use crate::settings;
use mojiroku_core::backup::{self, Found, Source, Words};
use mojiroku_core::summarize::custom;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};
use tauri::State;
use tauri_plugin_dialog::DialogExt;

/// In the data folder, for copies of a database that is read or written. Emptied at the start.
pub(crate) const SCRATCH_DIR: &str = ".backup-read";
const KEY: &str = "backup";

#[derive(Default)]
pub(crate) struct BackupState {
    /// The backup that the user chose, until they say what to do with it. Held while work runs.
    found: Mutex<Option<Found>>,
    stop: mojiroku_core::cancel::Registry,
}

impl BackupState {
    /// Only one at a time.
    fn work(&self) -> Result<MutexGuard<'_, Option<Found>>, String> {
        match self.found.try_lock() {
            Ok(found) => Ok(found),
            Err(TryLockError::Poisoned(e)) => Ok(e.into_inner()),
            Err(TryLockError::WouldBlock) => Err("error.backup.busy".into()),
        }
    }

    /// A long copy must not keep the app from quitting, and a stopped one tidies up.
    pub(crate) fn stop(&self) -> bool {
        self.stop.cancel(KEY)
    }
}

fn scratch(app: &AppHandle) -> Result<PathBuf, String> {
    let scratch = resolve_app_data_dir(app)?.join(SCRATCH_DIR);
    std::fs::create_dir_all(&scratch).map_err(|e| format!("error.backup.write: {e}"))?;
    Ok(scratch)
}

/// What the window asks the user about.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Missing {
    recordings: usize,
    /// Those of them whose audio is not in the backup.
    without_audio: usize,
    terms: usize,
    templates: usize,
}

/// The user's terms and templates. Templates that cannot be read are left out, or nothing could be backed up.
/// The settings say that they are damaged.
fn words(app: &AppHandle) -> Result<Words, String> {
    Ok(Words {
        terms: load_settings(app)?.dictionary,
        templates: custom::load(&resolve_app_data_dir(app)?).unwrap_or_default(),
    })
}

fn choose_folder(app: &AppHandle) -> Result<Option<PathBuf>, String> {
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    folder.into_path().map(Some).map_err(|e| e.to_string())
}

/// Tells the window how far the copy is, a few times a second, and asks whether to go on.
fn step<'a>(
    app: &'a AppHandle,
    ticket: &'a mojiroku_core::cancel::Ticket<'_>,
) -> impl FnMut(u64, u64) -> bool + 'a {
    let mut told: Option<Instant> = None;
    move |done, total| {
        if told.is_none_or(|at| at.elapsed() > Duration::from_millis(200)) {
            told = Some(Instant::now());
            let progress = Progress {
                stage: KEY.into(),
                done,
                total: Some(total),
                recording_id: None,
            };
            let _ = app.emit("backup://progress", progress);
        }
        !ticket.is_cancelled()
    }
}

/// Asks where to put it and makes the backup there. Returns the name of its folder, or `None` when the user
/// cancelled the dialog.
#[tauri::command(async)]
pub(crate) fn make_backup(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    state: State<'_, BackupState>,
    audio: bool,
) -> Result<Option<String>, String> {
    let _work = state.work()?;
    // Before the dialog: the user can click Stop beside it.
    let ticket = state.stop.begin(KEY);
    let Some(place) = choose_folder(&app)? else {
        return Ok(None);
    };
    ticket.check().map_err(core_err)?;
    if recording::is_in_app_data(&resolve_app_data_dir(&app)?, &place) {
        return Err("error.recording.export_into_app_data".into());
    }
    let rec_dir = resolve_recordings_dir(&app)?;
    let _quit_later = crate::saving::begin();
    let name = format!("mojiroku {}", chrono::Local::now().format("%Y-%m-%d"));
    let made = backup::make(
        Source {
            store: &store,
            audio: audio.then_some(rec_dir.as_path()),
            words: &words(&app)?,
        },
        &place,
        &name,
        &scratch(&app)?,
        audio_storage::change_files,
        &mut step(&app, &ticket),
    )
    .map_err(core_err)?;
    Ok(made.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// Asks for the folder of a backup. Returns how much of it is not here, or `None` when the user cancelled. `restore_backup` brings them back.
#[tauri::command(async)]
pub(crate) fn open_backup(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    state: State<'_, BackupState>,
) -> Result<Option<Missing>, String> {
    let mut found = state.work()?;
    *found = None;
    let Some(folder) = choose_folder(&app)? else {
        return Ok(None);
    };
    let backup = backup::open(&folder, &store, &scratch(&app)?).map_err(core_err)?;
    let here = words(&app)?;
    let missing = Missing {
        recordings: backup.missing.len(),
        without_audio: backup.without_audio,
        terms: settings::missing_terms(&here.terms, &backup.words.terms).len(),
        templates: custom::missing(&here.templates, &backup.words.templates).len(),
    };
    if missing.recordings + missing.terms + missing.templates > 0 {
        *found = Some(backup);
    }
    Ok(Some(missing))
}

/// Brings back what `open_backup` found. The recordings come first: after an error the rest can be had by doing
/// it again.
#[tauri::command(async)]
pub(crate) fn restore_backup(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    state: State<'_, BackupState>,
) -> Result<(), String> {
    let mut found = state.work()?;
    let backup = found.take().ok_or("error.backup.unreadable")?;
    let _quit_later = crate::saving::begin();
    let ticket = state.stop.begin(KEY);
    backup::restore(
        &backup,
        &store,
        &resolve_recordings_dir(&app)?,
        &mut step(&app, &ticket),
    )
    .map_err(core_err)?;
    let data_dir = resolve_app_data_dir(&app)?;
    custom::add_missing(&data_dir, &backup.words.templates).map_err(core_err)?;
    let _changing = settings::lock();
    let mut now = load_settings(&app)?;
    let new = settings::missing_terms(&now.dictionary, &backup.words.terms);
    if new.is_empty() {
        return Ok(());
    }
    now.dictionary.extend(new);
    settings::save(&data_dir, &now)
}

/// Forgets what `open_backup` found.
#[tauri::command(async)]
pub(crate) fn close_backup(state: State<'_, BackupState>) {
    if let Ok(mut found) = state.work() {
        *found = None;
    }
}

/// Stops the copy that runs. Nothing is left of it.
#[tauri::command]
pub(crate) fn stop_backup(state: State<'_, BackupState>) -> bool {
    state.stop()
}
