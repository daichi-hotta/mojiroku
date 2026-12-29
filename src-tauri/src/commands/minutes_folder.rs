//! Keeps minutes as Markdown files in a folder of the user (ADR-0092).

use super::*;
use mojiroku_core::export::minutes_file::{self, Saved};
use std::sync::Mutex;

/// One save at a time: the next one has to know which file the last one wrote.
static SAVING: Mutex<()> = Mutex::new(());

fn set_folder(app: &AppHandle, folder: String) -> Result<(), String> {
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

/// Saves no more minutes. The files stay.
#[tauri::command(async)]
pub(crate) fn forget_minutes_folder(app: AppHandle) -> Result<(), String> {
    set_folder(&app, String::new())
}

/// Brings the file of a recording up to date (`mojiroku_core::export::minutes_file::save`). Does nothing
/// without a folder.
#[tauri::command(async)]
pub(crate) fn save_minutes_file(
    app: AppHandle,
    store: tauri::State<'_, SqliteStore>,
    recording_id: String,
    content: String,
    new_minutes: bool,
) -> Result<(), String> {
    let _saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    let folder = load_settings(&app)?.minutes_folder;
    if folder.is_empty() {
        return Ok(());
    }
    let detail = store
        .get_recording_detail(&recording_id)
        .map_err(|e| e.to_string())?;
    let Some(recording) = detail.map(|d| d.recording) else {
        return Ok(());
    };
    let known = store
        .minutes_file(&recording_id)
        .map_err(|e| e.to_string())?;
    let saved = minutes_file::save(
        std::path::Path::new(&folder),
        known.as_ref(),
        recording.title.as_deref(),
        &recording.created_at,
        &content,
        new_minutes,
    )
    .map_err(|e| format!("error.minutes_folder.write: {e}"))?;
    if let Saved::Written(file) = saved {
        store
            .set_minutes_file(&recording_id, &file)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
