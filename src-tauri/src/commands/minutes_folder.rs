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

/// Saves no more minutes. The files stay.
#[tauri::command(async)]
pub(crate) fn forget_minutes_folder(app: AppHandle) -> Result<(), String> {
    set_folder(&app, String::new())
}

/// The day of a recording where the user is. `created_at` is in UTC, and a morning in Japan is the day before.
fn day<Tz: chrono::TimeZone>(created_at: &str, here: &Tz) -> String {
    match chrono::DateTime::parse_from_rfc3339(created_at) {
        Ok(at) => at.with_timezone(here).date_naive().to_string(),
        Err(_) => created_at.chars().take(10).collect(),
    }
}

/// The recordings whose new minutes could not be written into the folder.
#[tauri::command(async)]
pub(crate) fn owed_minutes_files(
    app: AppHandle,
    store: tauri::State<'_, SqliteStore>,
) -> Result<Vec<String>, String> {
    let folder = load_settings(&app)?.minutes_folder;
    if folder.is_empty() {
        return Ok(vec![]);
    }
    store.owed_minutes_files(&folder).map_err(|e| e.to_string())
}

/// Brings the file of a recording up to date (`mojiroku_core::export::minutes_file::save`). Does nothing
/// without a folder. New minutes that cannot be written stay owed, and any later call writes them.
#[tauri::command(async)]
pub(crate) fn save_minutes_file(
    app: AppHandle,
    store: tauri::State<'_, SqliteStore>,
    recording_id: String,
    content: String,
    new_minutes: bool,
) -> Result<(), String> {
    // Quitting waits, or the app would not know its own file at the next start.
    let _quit_later = crate::saving::begin();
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
    let db = |e: mojiroku_core::CoreError| e.to_string();
    let known = store.minutes_file(&recording_id, &folder).map_err(db)?;
    let owed = store
        .owed_minutes_files(&folder)
        .map_err(db)?
        .contains(&recording_id);
    let new_minutes = new_minutes || owed;
    let saved = minutes_file::save(
        std::path::Path::new(&folder),
        known.as_ref(),
        recording.title.as_deref(),
        &day(&recording.created_at, &chrono::Local),
        &content,
        new_minutes,
    );
    match saved {
        Ok(Saved::Written(file)) => store.set_minutes_file(&recording_id, &folder, &file),
        Ok(Saved::Kept) if owed => store.set_minutes_file_owed(&recording_id, &folder, false),
        Ok(Saved::Kept) => Ok(()),
        Err(e) => {
            if new_minutes {
                store
                    .set_minutes_file_owed(&recording_id, &folder, true)
                    .map_err(db)?;
            }
            return Err(format!("error.minutes_folder.write: {e}"));
        }
    }
    .map_err(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_morning_in_japan_is_not_the_day_before() {
        let japan = chrono::FixedOffset::east_opt(9 * 3600).unwrap();
        assert_eq!(day("2026-12-28T23:30:00.123+00:00", &japan), "2026-12-29");
        assert_eq!(day("2026-12-28T10:00:00Z", &japan), "2026-12-28");
        assert_eq!(day("2026-12-28 old", &japan), "2026-12-28");
    }
}
