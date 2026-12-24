//! Keeps what was dictated, and gives it to the dictation page (ADR-0065).

use std::time::Duration;

use chrono::Utc;
use mojiroku_core::audio::decode_to_pcm16k_mono;
use mojiroku_core::dictation::{spoken_text, tidy_text, Dictation, DictationHistory};
use mojiroku_core::lang::Lang;
use mojiroku_core::models::{DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL};
use mojiroku_core::stt::{SttEngine, WhisperStt};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{
    core_err, load_settings, resolve_app_data_dir, resolve_models_dir, try_acquire_live_job,
};

/// Tells the dictation page to read the history again. Has no content.
const CHANGED: &str = "dictations://changed";
const LOOK_FOR_OLD_AUDIO: Duration = Duration::from_secs(60 * 60);
/// As many entries as the page asks for at once.
const PAGE: u32 = 50;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// Whether the user types a password now, as far as macOS knows.
pub(super) fn is_password_field() -> bool {
    // SAFETY: takes nothing and only reads.
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// Opens the history and removes old audio, now and as long as mojiroku runs. Dictation works without
/// the history too.
pub(super) fn open(app: &AppHandle) {
    let opened = resolve_app_data_dir(app)
        .and_then(|folder| DictationHistory::open(&folder).map_err(core_err));
    match opened {
        Ok(history) => app.manage(history),
        Err(error) => return eprintln!("dictation history: {error}"),
    };
    let app = app.clone();
    std::thread::spawn(move || loop {
        if let Err(error) = app.state::<DictationHistory>().remove_old_audio(Utc::now()) {
            eprintln!("dictation history: {error}");
        }
        std::thread::sleep(LOOK_FOR_OLD_AUDIO);
    });
}

/// On its own thread, because the next dictation must not wait for the disk.
pub(super) fn save(
    app: &AppHandle,
    front_app: Option<String>,
    text: String,
    is_typed: bool,
    samples: Vec<f32>,
) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(history) = app.try_state::<DictationHistory>() else {
            return;
        };
        let saved = history.add(Utc::now(), front_app.as_deref(), &text, is_typed, &samples);
        if let Err(error) = saved {
            eprintln!("dictation history: {error}");
        }
        let _ = app.emit(CHANGED, ());
    });
}

fn history(app: &AppHandle) -> Result<State<'_, DictationHistory>, String> {
    app.try_state().ok_or("error.dictation.history".into())
}

/// The newest first, those before the entry `before` if it is given.
#[tauri::command]
pub(crate) fn list_dictations(
    app: AppHandle,
    search: String,
    before: Option<String>,
) -> Result<Vec<Dictation>, String> {
    history(&app)?
        .list(&search, before.as_deref(), PAGE)
        .map_err(core_err)
}

#[tauri::command]
pub(crate) fn count_dictations(app: AppHandle) -> Result<u32, String> {
    history(&app)?.count().map_err(core_err)
}

#[tauri::command]
pub(crate) fn correct_dictation(app: AppHandle, id: String, text: String) -> Result<(), String> {
    history(&app)?.set_text(&id, &text).map_err(core_err)
}

#[tauri::command]
pub(crate) fn delete_dictation(app: AppHandle, id: String) -> Result<(), String> {
    history(&app)?.delete(&id).map_err(core_err)
}

#[tauri::command]
pub(crate) fn delete_all_dictations(app: AppHandle) -> Result<(), String> {
    history(&app)?.delete_all().map_err(core_err)
}

/// The path of the audio, or `None` once it is deleted.
#[tauri::command]
pub(crate) fn dictation_audio_src(app: AppHandle, id: String) -> Result<Option<String>, String> {
    let audio = history(&app)?.audio(&id).map_err(core_err)?;
    let Some(audio) = audio else {
        return Ok(None);
    };
    app.asset_protocol_scope()
        .allow_file(&audio)
        .map_err(|error| error.to_string())?;
    Ok(Some(audio.to_string_lossy().into_owned()))
}

/// A second transcript. It takes more care than the first, for which the user waited. The entry stays
/// as it is until the user chooses.
#[tauri::command]
pub(crate) async fn transcribe_dictation_again(
    app: AppHandle,
    id: String,
) -> Result<String, String> {
    let audio = history(&app)?.audio(&id).map_err(core_err)?;
    let audio = audio.ok_or("error.dictation.audio_gone")?;
    let models = resolve_models_dir(&app)?;
    let settings = load_settings(&app)?;
    let lang = Lang::from_code(settings.effective_transcribe_language());
    let permit = try_acquire_live_job().ok_or("error.dictation.busy")?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let samples = decode_to_pcm16k_mono(&audio)?;
        let vad_model = models.join(DEFAULT_VAD_MODEL);
        let transcript = WhisperStt::load(models.join(DEFAULT_WHISPER_MODEL), Some(vad_model))?
            .with_required_vad()
            .with_terms(&settings.dictionary)
            .transcribe(&samples, Some(lang.code()))?;
        Ok(tidy_text(&spoken_text(&transcript, lang), lang))
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(core_err)
}
