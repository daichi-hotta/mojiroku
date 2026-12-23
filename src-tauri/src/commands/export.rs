//! Notion, Slack and calendar integration commands.

use super::*;
use crate::oauth;
use crate::secrets::{CALENDAR_ICAL_KEY, NOTION_TOKEN_KEY, SLACK_WEBHOOK_KEY};
use tauri::State;

/// Export meeting minutes to a Notion page using the integration token.
#[tauri::command]
pub(crate) async fn export_to_notion(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<String, String> {
    // Own the payload here to avoid moving State into the worker.
    let detail = resolve_recording_detail(&store, &recording_id)?;
    let cfg = load_settings(&app)?;
    let parent_id = cfg.notion_parent_id.trim().to_string();
    if parent_id.is_empty() {
        return Err("error.export.notion_parent_missing".to_string());
    }

    // Use the current app language for headings and default text.
    let lang = mojiroku_core::lang::Lang::from_code(cfg.effective_language());
    let template_names = custom_template_names(&app);

    // Keychain permission dialogs and HTTP calls can block.
    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let token = get_secret_or_error(NOTION_TOKEN_KEY, "error.export.notion_not_connected")?;
        mojiroku_core::export::NotionExporter {
            token,
            parent_id,
            lang,
            template_names,
        }
        .export(&detail)
        .map_err(core_err)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Post summaries through a Slack incoming webhook.
#[tauri::command]
pub(crate) async fn export_to_slack(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    recording_id: String,
) -> Result<(), String> {
    // Own the payload before leaving this scope.
    let detail = resolve_recording_detail(&store, &recording_id)?;

    // Use the current app language for labels and default titles.
    let lang = mojiroku_core::lang::Lang::from_code(load_settings(&app)?.effective_language());
    let template_names = custom_template_names(&app);

    // Run blocking Keychain and HTTP calls off the UI thread.
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let webhook = get_secret_or_error(SLACK_WEBHOOK_KEY, "error.export.slack_not_connected")?;
        mojiroku_core::export::SlackExporter {
            webhook_url: webhook,
            lang,
            template_names,
        }
        .export(&detail)
        .map_err(core_err)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Resolve current custom template names for summary headings.
fn custom_template_names(app: &AppHandle) -> std::collections::HashMap<String, String> {
    resolve_app_data_dir(app)
        .ok()
        .and_then(|dir| mojiroku_core::summarize::custom::load(&dir).ok())
        .map(|list| list.into_iter().map(|t| (t.id, t.name)).collect())
        .unwrap_or_default()
}

/// Read upcoming events from the private Google Calendar iCal feed.
#[tauri::command]
pub(crate) async fn list_calendar_events(
) -> Result<Vec<mojiroku_core::calendar::CalendarEvent>, String> {
    let now = chrono::Local::now().fixed_offset();
    // Run blocking Keychain and HTTP calls off the UI thread.
    tauri::async_runtime::spawn_blocking(move || fetch_calendar_events(now))
        .await
        .map_err(|e| e.to_string())?
}

/// Shared blocking calendar fetch for settings and scheduling.
pub(crate) fn fetch_calendar_events(
    now: chrono::DateTime<chrono::FixedOffset>,
) -> Result<Vec<mojiroku_core::calendar::CalendarEvent>, String> {
    use mojiroku_core::calendar::{DEFAULT_MAX_EVENTS, DEFAULT_WINDOW_DAYS};
    if secrets::get(oauth::GOOGLE_REFRESH_KEY)?
        .filter(|s| !s.trim().is_empty())
        .is_some()
    {
        let token = oauth::valid_google_access_token()?;
        return mojiroku_core::calendar::fetch_calendar_api(
            &token,
            now,
            DEFAULT_WINDOW_DAYS,
            DEFAULT_MAX_EVENTS,
        )
        .map_err(core_err);
    }
    let url = get_secret_or_error(CALENDAR_ICAL_KEY, "error.calendar.not_connected")?;
    mojiroku_core::calendar::CalendarFeed { ical_url: url }
        .fetch_upcoming(now, DEFAULT_WINDOW_DAYS, DEFAULT_MAX_EVENTS)
        .map_err(core_err)
}

/// Connect external services through OAuth.
#[tauri::command]
pub(crate) async fn oauth_connect(app: AppHandle, provider: String) -> Result<(), String> {
    match provider.as_str() {
        "slack" => oauth::connect_slack(app).await,
        "google" => oauth::connect_google(app).await,
        "notion" => oauth::connect_notion(app).await,
        other => Err(format!("未対応の連携プロバイダ: {other}")),
    }
}

/// List Notion pages available as export destinations.
#[tauri::command(async)]
pub(crate) fn notion_accessible_pages() -> Result<Vec<mojiroku_core::export::NotionPage>, String> {
    let token = get_secret_or_error(NOTION_TOKEN_KEY, "error.export.notion_not_connected")?;
    mojiroku_core::export::notion_accessible_pages(&token).map_err(core_err)
}
