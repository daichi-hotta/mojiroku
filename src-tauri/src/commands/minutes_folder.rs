//! Keeps minutes as Markdown files in a folder of the user (ADR-0092).

use super::*;
use mojiroku_core::export::minutes_file::{self, Saved};
use std::sync::Mutex;

/// One save at a time: the next one has to know which file the last one wrote.
static SAVING: Mutex<()> = Mutex::new(());

fn set_folder(app: &AppHandle, folder: String) -> Result<(), String> {
    let _changing = crate::settings::lock();
    let mut settings = load_settings(app)?;
    settings.minutes_folder = folder;
    let data_dir = resolve_app_data_dir(app)?;
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
    crate::settings::save(&data_dir, &settings)
}

/// Asks for the folder with the dialog of the system, so the app window never names a path. Returns the
/// folder, or `None` when the user cancelled.
#[tauri::command(async)]
pub(crate) fn choose_minutes_folder(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = folder.into_path().map_err(|e| e.to_string())?;
    if super::recording::is_in_app_data(&resolve_app_data_dir(&app)?, &folder) {
        return Err("error.recording.export_into_app_data".into());
    }
    let folder = folder
        .to_str()
        .ok_or("error.minutes_folder.write")?
        .to_string();
    set_folder(&app, folder.clone())?;
    Ok(Some(folder))
}

/// Saves no more minutes, also none that could not be written before. The files stay.
#[tauri::command(async)]
pub(crate) fn forget_minutes_folder(
    app: AppHandle,
    store: tauri::State<'_, SqliteStore>,
) -> Result<(), String> {
    set_folder(&app, String::new())?;
    store.clear_owed_minutes_files(None).map_err(db)
}

fn db(e: mojiroku_core::CoreError) -> String {
    e.to_string()
}

/// Remembers that the file of a recording has to be written, before the work on it begins. Quitting, a
/// failure and another folder leave it owed. An update is owed only to a file that is there.
#[tauri::command(async)]
pub(crate) fn owe_minutes_file(
    app: AppHandle,
    store: tauri::State<'_, SqliteStore>,
    recording_id: String,
    new_minutes: bool,
) -> Result<(), String> {
    let folder = load_settings(&app)?.minutes_folder;
    if folder.is_empty() {
        return Ok(());
    }
    if !new_minutes {
        let known = store.minutes_file(&recording_id, &folder).map_err(db)?;
        if known.is_none() {
            return Ok(());
        }
    }
    store
        .owe_minutes_file(&recording_id, new_minutes)
        .map_err(db)
}

/// The recordings whose file has to be written.
#[tauri::command(async)]
pub(crate) fn owed_minutes_files(
    store: tauri::State<'_, SqliteStore>,
) -> Result<Vec<String>, String> {
    let owed = store.owed_minutes_files().map_err(db)?;
    Ok(owed.into_iter().map(|(id, _)| id).collect())
}

/// Brings the file of a recording up to date (`mojiroku_core::export::minutes_file::save`). `date` is the
/// day of the recording where the user is. Does nothing without a folder.
#[tauri::command(async)]
pub(crate) fn save_minutes_file(
    app: AppHandle,
    store: tauri::State<'_, SqliteStore>,
    recording_id: String,
    date: String,
    content: String,
) -> Result<(), String> {
    // Only a date may get into the name from the web view.
    let date: chrono::NaiveDate = date.parse().map_err(|_| "error.minutes_folder.write")?;
    // Quitting waits, or the app would not know its own file at the next start.
    let _quit_later = crate::saving::begin();
    let _saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    let folder = load_settings(&app)?.minutes_folder;
    if folder.is_empty() {
        return Ok(());
    }
    let detail = store.get_recording_detail(&recording_id).map_err(db)?;
    let Some(recording) = detail.map(|d| d.recording) else {
        return Ok(());
    };
    let known = store.minutes_file(&recording_id, &folder).map_err(db)?;
    let new_minutes = store
        .owed_minutes_files()
        .map_err(db)?
        .contains(&(recording_id.clone(), true));
    let saved = minutes_file::save(
        std::path::Path::new(&folder),
        known.as_ref(),
        recording.title.as_deref(),
        &date.to_string(),
        &content,
        new_minutes,
    )
    .map_err(|e| format!("error.minutes_folder.write: {e}"))?;
    if let Saved::Written(file) = saved {
        store
            .set_minutes_file(&recording_id, &folder, &file)
            .map_err(db)?;
    }
    store
        .clear_owed_minutes_files(Some(&recording_id))
        .map_err(db)
}
