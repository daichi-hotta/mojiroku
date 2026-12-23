//! 設定の要約テンプレート（Issue #313、#189 の設定画面の裏側）。保存・検証はすべて
//! `mojiroku_core::summarize::custom` にあり、ここはアプリのデータフォルダを渡すだけ。

use mojiroku_core::lang::Lang;
use mojiroku_core::schemas::SummaryTemplate;
use mojiroku_core::summarize::{builtin_templates, custom, custom::CustomTemplate};
use serde::Serialize;
use tauri::AppHandle;

use super::{core_err, load_settings, resolve_app_data_dir};

#[derive(Serialize)]
pub(crate) struct SummaryTemplates {
    /// 組み込みの 3 つ。instruction はアプリ言語、順序は `builtin_templates` のまま。
    builtin: Vec<SummaryTemplate>,
    custom: Vec<CustomTemplate>,
}

/// 読めないテンプレートファイルは空の一覧にせず `error.template.unreadable` で失敗する。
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
