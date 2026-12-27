//! Stands in for dictation (ADR-0065) on Windows, where it is not built yet. The screens hide it; a
//! call that comes anyway finds no history and no permission.

use tauri::AppHandle;

use crate::settings::Settings;

const NOT_HERE: &str = "error.dictation.not_on_windows";

#[derive(serde::Serialize)]
pub(crate) struct DictationStatus {
    shortcut: bool,
    accessibility: bool,
    access_by_hand: bool,
    microphone: bool,
    speech_model: bool,
}

#[tauri::command]
pub(crate) fn dictation_status() -> DictationStatus {
    DictationStatus {
        shortcut: false,
        accessibility: false,
        access_by_hand: false,
        microphone: false,
        speech_model: false,
    }
}

#[tauri::command]
pub(crate) fn request_dictation_access() {}

/// The other settings are saved in the same call, so this must not fail unless dictation goes on.
pub(crate) fn change_shortcut(
    _app: &AppHandle,
    _old: &Settings,
    new: &Settings,
) -> Result<(), String> {
    if new.dictation_enabled {
        return Err(NOT_HERE.into());
    }
    Ok(())
}

pub(crate) mod guide {
    use super::NOT_HERE;

    #[tauri::command]
    pub(crate) fn access_guide() -> Result<(), &'static str> {
        Err(NOT_HERE)
    }

    #[tauri::command]
    pub(crate) fn close_access_guide() {}

    #[tauri::command]
    pub(crate) fn return_to_system_settings() {}
}

pub(crate) mod history {
    use mojiroku_core::dictation::Dictation;

    use super::NOT_HERE;

    #[tauri::command]
    pub(crate) fn list_dictations() -> Vec<Dictation> {
        Vec::new()
    }

    #[tauri::command]
    pub(crate) fn count_dictations() -> u32 {
        0
    }

    #[tauri::command]
    pub(crate) fn correct_dictation() -> Result<(), &'static str> {
        Err(NOT_HERE)
    }

    #[tauri::command]
    pub(crate) fn delete_dictation() -> Result<(), &'static str> {
        Err(NOT_HERE)
    }

    #[tauri::command]
    pub(crate) fn delete_all_dictations() {}

    #[tauri::command]
    pub(crate) fn dictation_audio_src() -> Option<String> {
        None
    }

    #[tauri::command]
    pub(crate) fn transcribe_dictation_again() -> Result<String, &'static str> {
        Err(NOT_HERE)
    }

    #[tauri::command]
    pub(crate) fn cancel_dictation_again() {}
}
