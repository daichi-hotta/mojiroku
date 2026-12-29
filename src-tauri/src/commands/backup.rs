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
    /// Those for which the app has no room.
    terms_left: usize,
    templates_left: usize,
    /// The terms and templates of the backup cannot be read.
    words_damaged: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Made {
    /// The name of its folder.
    name: String,
    /// The templates of the user cannot be read, so they are not in it.
    without_templates: bool,
}

/// The user's terms and templates, and whether all templates are there. Those that cannot be read are left out,
/// or nothing could be backed up.
fn words(app: &AppHandle) -> Result<(Words, bool), String> {
    let templates = custom::load(&resolve_app_data_dir(app)?);
    let complete = templates.is_ok();
    let words = Words {
        terms: load_settings(app)?.dictionary,
        templates: templates.unwrap_or_default(),
    };
    Ok((words, complete))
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

/// Asks where to put it and makes the backup there. Returns `None` when the user cancelled the dialog.
#[tauri::command(async)]
pub(crate) fn make_backup(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    state: State<'_, BackupState>,
    audio: bool,
) -> Result<Option<Made>, String> {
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
    let complete = std::cell::Cell::new(true);
    let made = backup::make(
        Source {
            store: &store,
            audio: audio.then_some(rec_dir.as_path()),
            words: &|| {
                let (words, all) = words(&app).map_err(mojiroku_core::CoreError::Io)?;
                complete.set(all);
                Ok(words)
            },
        },
        &place,
        &name,
        &scratch(&app)?,
        audio_storage::change_files,
        &mut step(&app, &ticket),
    )
    .map_err(core_err)?;
    Ok(made.file_name().map(|n| Made {
        name: n.to_string_lossy().into_owned(),
        without_templates: !complete.get(),
    }))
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
    let (here, _) = words(&app)?;
    let (terms, terms_left) = settings::missing_terms(&here.terms, &backup.words.terms);
    let (templates, templates_left) = custom::missing(&here.templates, &backup.words.templates);
    let missing = Missing {
        recordings: backup.missing.len(),
        without_audio: backup.without_audio,
        terms: terms.len(),
        templates: templates.len(),
        terms_left,
        templates_left,
        words_damaged: backup.words_damaged,
    };
    if missing.recordings + missing.terms + missing.templates > 0 {
        *found = Some(backup);
    }
    Ok(Some(missing))
}

/// Brings back what `open_backup` found. The recordings come first. When they are back but terms or templates could
/// not be saved, that is no error of the whole: the reason is returned, and doing it again brings the rest.
#[tauri::command(async)]
pub(crate) fn restore_backup(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    state: State<'_, BackupState>,
) -> Result<Option<String>, String> {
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
    // Each on its own, so that a damaged file of one does not keep the other away.
    let templates = resolve_app_data_dir(&app)
        .and_then(|dir| custom::add_missing(&dir, &backup.words.templates).map_err(core_err));
    let terms = add_terms(&app, &backup.words.terms);
    Ok(templates.and(terms).err())
}

fn add_terms(app: &AppHandle, from: &[String]) -> Result<(), String> {
    let _changing = settings::lock();
    let mut now = load_settings(app)?;
    let (new, _) = settings::missing_terms(&now.dictionary, from);
    if new.is_empty() {
        return Ok(());
    }
    now.dictionary.extend(new);
    settings::save(&resolve_app_data_dir(app)?, &now)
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
