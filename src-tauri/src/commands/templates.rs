//! Summary template settings (Issues #313 and #189). Pass the app data directory to
//! mojiroku_core::summarize::custom for validation and storage.

use mojiroku_core::lang::Lang;
use mojiroku_core::schemas::SummaryTemplate;
use mojiroku_core::summarize::{builtin_templates, custom, custom::CustomTemplate};
use serde::Serialize;
use tauri::AppHandle;

use super::{core_err, load_settings, resolve_app_data_dir};

#[derive(Serialize)]
pub(crate) struct SummaryTemplates {
    /// Return the three built-ins in their original order with localized instructions.
    builtin: Vec<SummaryTemplate>,
    custom: Vec<CustomTemplate>,
}

/// Unreadable files must return error.template.unreadable instead of an empty list.
#[tauri::command(async)]
pub(crate) fn list_summary_templates(app: AppHandle) -> Result<SummaryTemplates, String> {
    let lang = Lang::from_code(load_settings(&app)?.effective_language());
    let custom = custom::load(&resolve_app_data_dir(&app)?).map_err(core_err)?;
    Ok(SummaryTemplates {
        builtin: builtin_templates(lang),
        custom,
    })
}

#[tauri::command(async)]
pub(crate) fn add_summary_template(
    app: AppHandle,
    name: String,
    prompt: String,
) -> Result<CustomTemplate, String> {
    custom::add(&resolve_app_data_dir(&app)?, &name, &prompt).map_err(core_err)
}

#[tauri::command(async)]
pub(crate) fn update_summary_template(
    app: AppHandle,
    id: String,
    name: String,
    prompt: String,
) -> Result<CustomTemplate, String> {
    custom::update(&resolve_app_data_dir(&app)?, &id, &name, &prompt).map_err(core_err)
}

#[tauri::command(async)]
pub(crate) fn delete_summary_template(app: AppHandle, id: String) -> Result<(), String> {
    custom::delete(&resolve_app_data_dir(&app)?, &id).map_err(core_err)
}
