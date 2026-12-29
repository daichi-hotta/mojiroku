//! Settings, credentials and text export commands.

use super::*;
use crate::settings;

/// Read preferences or defaults without exposing secrets.
#[tauri::command]
pub(crate) fn get_settings(app: AppHandle) -> Result<settings::Settings, String> {
    load_settings(&app)
}

/// Changes the terms from `before`, the list that the window had, to `after`. Returns the saved ones, which can have
/// more: those that came from a backup meanwhile.
#[tauri::command]
pub(crate) fn change_terms(
    app: AppHandle,
    before: Vec<String>,
    after: Vec<String>,
) -> Result<Vec<String>, String> {
    let _changing = settings::lock();
    let data_dir = resolve_app_data_dir(&app)?;
    // With the defaults in place of a file that cannot be read, all of `before` would seem to be removed.
    let mut now = settings::load_readable(&data_dir)?;
    let terms = settings::change_terms(&now.dictionary, &before, after);
    now.dictionary = settings::clean_dictionary(&terms)?;
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
    settings::save(&data_dir, &now)?;
    Ok(now.dictionary)
}

/// Replace settings.json atomically. Only changes to the effective transcription language
/// switch languages in a running meeting (Issue #365).
#[tauri::command]
pub(crate) fn set_settings(
    app: AppHandle,
    meeting: tauri::State<'_, crate::meeting_language::MeetingLanguageState>,
    mut settings: settings::Settings,
) -> Result<(), String> {
    let _changing = settings::lock();
    let old = load_settings(&app);
    // Only `change_terms` changes them, because the window can have an older list. If the file cannot be read, that
    // list is all there is.
    settings.dictionary =
        match resolve_app_data_dir(&app).and_then(|dir| settings::load_readable(&dir)) {
            Ok(old) => old.dictionary,
            Err(_) => settings::clean_dictionary(&settings.dictionary)?,
        };
    settings.minutes_folder = match &old {
        Ok(old) => old.minutes_folder.clone(),
        Err(_) => String::new(),
    };
    if let Ok(old) = &old {
        crate::shortcuts::change(&app, old, &settings)?;
        if let Err(e) = crate::dictation::change_shortcut(&app, old, &settings) {
            put_keys_back(&app, &settings, old);
            return Err(e);
        }
    }
    let before = old
        .as_ref()
        .map(|s| s.effective_transcribe_language().to_owned());
    let old_language = old.as_ref().map(|s| s.effective_language().to_owned());
    let saved = resolve_app_data_dir(&app).and_then(|data_dir| {
        std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
        settings::save(&data_dir, &settings)
    });
    if let Err(e) = saved {
        if let Ok(old) = &old {
            put_keys_back(&app, &settings, old);
        }
        return Err(e);
    }
    let language = settings.effective_language();
    if old_language.as_deref() != Ok(language) {
        crate::tray::set_language(&app, mojiroku_core::lang::Lang::from_code(language));
    }
    let after = settings.effective_transcribe_language();
    if before.is_ok_and(|before| before != after) {
        // No meeting running is fine: the next one starts in the new language.
        let _ = crate::meeting_language::set(&meeting, after);
    }
    crate::first_use::look_again(&app); // for a model that was chosen now
    Ok(())
}

/// After a refusal or a failed save, the keys are again those that the file still names.
fn put_keys_back(app: &AppHandle, refused: &settings::Settings, saved: &settings::Settings) {
    let _ = crate::shortcuts::change(app, refused, saved);
    let _ = crate::dictation::change_shortcut(app, refused, saved);
}

/// The settings screen waits for keys to choose, or does so no longer.
#[tauri::command]
pub(crate) fn ask_for_keys(ask: bool) {
    crate::shortcuts::ask_for_keys(ask);
}

/// Whether the keys that start and stop a recording work, which is also so when none are chosen.
#[tauri::command]
pub(crate) fn record_shortcut_works(app: AppHandle) -> Result<bool, String> {
    Ok(crate::shortcuts::works(&load_settings(&app)?))
}

/// Allow only known credential slots from the webview.
fn is_known_secret(name: &str) -> bool {
    name == secrets::NOTION_TOKEN_KEY
        || name == secrets::SLACK_WEBHOOK_KEY
        || name == secrets::CALENDAR_ICAL_KEY
        || name == crate::oauth::GOOGLE_ACCESS_KEY
        || name == crate::oauth::GOOGLE_REFRESH_KEY
        || name == crate::oauth::GOOGLE_EXPIRY_KEY
        || name == secrets::byok_key_name("anthropic")
        || name == secrets::byok_key_name("openai")
}

/// The webview may write only BYOK keys. Rust OAuth owns Notion, Slack and Google tokens.
/// Otherwise a compromised webview could replace export credentials and redirect minutes.
fn is_settable_secret(name: &str) -> bool {
    name == secrets::byok_key_name("anthropic") || name == secrets::byok_key_name("openai")
}

fn ensure_known_secret(name: &str) -> Result<(), String> {
    if is_known_secret(name) {
        Ok(())
    } else {
        Err(format!("error.secret.unknown_key: {name}"))
    }
}

/// Save a secret in Keychain without returning its value.
#[tauri::command(async)]
pub(crate) fn set_secret(name: String, value: String) -> Result<(), String> {
    if !is_settable_secret(&name) {
        return Err(format!("error.secret.unknown_key: {name}"));
    }
    secrets::set(&name, &value)
}

/// Delete a secret even if already absent.
#[tauri::command(async)]
pub(crate) fn delete_secret(name: String) -> Result<(), String> {
    ensure_known_secret(&name)?;
    secrets::delete(&name)
}

/// Return only presence for UI badges.
#[tauri::command(async)]
pub(crate) fn has_secret(name: String) -> Result<bool, String> {
    ensure_known_secret(&name)?;
    secrets::has(&name)
}

/// Open the save dialog in Rust. Only write to a path selected by the user, never a path
/// from the webview. Return Ok(false) on cancellation. Keep dialogs and writes off the UI thread.
#[tauri::command(async)]
pub(crate) fn export_text_file(
    app: AppHandle,
    default_name: String,
    ext: String,
    filter_name: String,
    content: String,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_file_name(&default_name)
        .add_filter(&filter_name, &[&ext])
        .blocking_save_file();
    let Some(path) = picked else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&path, content).map_err(|e| format!("file write: {e}"))?;
    Ok(true)
}

/// Save a Word file. As with `export_text_file`, only the save dialog names the path.
/// `write_export` removes a file that could not be written to its end.
#[tauri::command(async)]
pub(crate) fn export_docx(
    app: AppHandle,
    default_name: String,
    document_body: String,
    title: String,
    lang: String,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app
        .dialog()
        .file()
        .set_file_name(&default_name)
        .add_filter("Word", &["docx"])
        .blocking_save_file();
    let Some(path) = picked else {
        return Ok(false);
    };
    let dest = path.into_path().map_err(|e| e.to_string())?;
    let lang = mojiroku_core::lang::Lang::from_code(&lang);
    let failed = |e: std::io::Error| format!("error.recording.audio_write: {e}");
    super::recording::write_export(&resolve_app_data_dir(&app)?, &dest, |tmp| {
        let mut file = std::fs::File::create(tmp).map_err(failed)?;
        mojiroku_core::export::docx::write_docx(&document_body, &title, lang, &mut file)
            .map_err(|e| format!("error.recording.audio_write: {e}"))?;
        file.sync_all().map_err(failed)
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_can_set_only_byok_keys() {
        assert!(is_settable_secret(&secrets::byok_key_name("anthropic")));
        assert!(is_settable_secret(&secrets::byok_key_name("openai")));
        for name in [
            secrets::NOTION_TOKEN_KEY,
            secrets::SLACK_WEBHOOK_KEY,
            secrets::CALENDAR_ICAL_KEY,
            crate::oauth::GOOGLE_ACCESS_KEY,
            crate::oauth::GOOGLE_REFRESH_KEY,
            crate::oauth::GOOGLE_EXPIRY_KEY,
        ] {
            assert!(!is_settable_secret(name), "{name} must not be settable");
            // The webview can still disconnect integrations and check their status.
            assert!(is_known_secret(name), "{name} must stay deletable");
        }
    }
}
