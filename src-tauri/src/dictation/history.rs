//! Keeps what was dictated, and gives it to the dictation page (ADR-0065).

use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use chrono::Utc;
use mojiroku_core::audio::decode_to_pcm16k_mono;
use mojiroku_core::cancel;
use mojiroku_core::dictation::{
    remove_old_audio, spoken_text, tidy_text, Dictation, DictationHistory,
};
use mojiroku_core::lang::Lang;
use mojiroku_core::models::{DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL};
use mojiroku_core::stt::{SttEngine, WhisperStt};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::transcription::{until_cancelled, SidecarStop};
use crate::commands::{
    acquire_heavy_job_for, core_err, emit_progress_for, load_settings, resolve_app_data_dir,
    resolve_models_dir,
};
use crate::jobs::JOB_CANCELED;

use super::away;

/// Tells the dictation page to read the history again. Has no content.
const CHANGED: &str = "dictations://changed";
/// The progress of a second transcript: "queued", then "transcribe".
const AGAIN: &str = "dictations://again";
/// Not longer, because the clock of a waiting thread stands still while the Mac sleeps.
const LOOK_FOR_OLD_AUDIO: Duration = Duration::from_secs(5 * 60);
/// As many entries as the page asks for at once.
const PAGE: u32 = 50;

/// One stop flag for each second transcript.
#[derive(Default)]
pub(crate) struct AgainCancels(cancel::Registry);

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// Whether the user types a password now, as far as macOS knows. The one that unlocks the Mac does not
/// count: nothing is dictated there.
pub(super) fn is_password_field() -> bool {
    // SAFETY: takes nothing and only reads.
    unsafe { IsSecureEventInputEnabled() != 0 && !away::is_locked() }
}

/// Opens the history and removes old audio, now and as long as mojiroku runs. Dictation works without
/// the history too, and the audio goes even if the history cannot be opened.
pub(super) fn open(app: &AppHandle) {
    let folder = match resolve_app_data_dir(app) {
        Ok(folder) => folder,
        Err(error) => return eprintln!("dictation history: {error}"),
    };
    match DictationHistory::open(&folder) {
        Ok(history) => _ = app.manage(history),
        Err(error) => eprintln!("dictation history: {error}"),
    }
    std::thread::spawn(move || loop {
        if let Err(error) = remove_old_audio(&folder, SystemTime::now()) {
            eprintln!("dictation history: {error}");
        }
        std::thread::sleep(LOOK_FOR_OLD_AUDIO);
    });
}

/// On its own thread, because the next dictation must not wait for the disk.
pub(super) fn save(
    app: &AppHandle,
    front_app: Option<String>,
    lang: Lang,
    text: String,
    is_typed: bool,
    samples: Vec<f32>,
) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(history) = app.try_state::<DictationHistory>() else {
            return;
        };
        let front_app = front_app.as_deref();
        if let Err(error) = history.add(Utc::now(), front_app, lang, &text, is_typed, &samples) {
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
    cancels: State<'_, AgainCancels>,
    id: String,
) -> Result<String, String> {
    // First, so that a stop right after the start finds it.
    let ticket = cancels.0.begin(&id);
    let audio = history(&app)?.audio(&id).map_err(core_err)?;
    let audio = audio.ok_or("error.dictation.audio_gone")?;
    let lang = history(&app)?.lang(&id).map_err(core_err)?;
    let lang = lang.ok_or("error.dictation.gone")?;
    let models = resolve_models_dir(&app)?;
    let terms = load_settings(&app)?.dictionary;
    let stop = SidecarStop {
        ticket: &ticket,
        // There is no sidecar to wait for. Whisper stops by itself through the flag, and lets go of
        // the permit then.
        running: &AtomicBool::new(false),
    };
    let flag = ticket.flag();
    let work = async {
        let permit = acquire_heavy_job_for(&app, AGAIN, Some(&id)).await;
        emit_progress_for(&app, AGAIN, Some(&id), "transcribe", 0, None);
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            let _cancel = cancel::scope(flag);
            let samples = decode_to_pcm16k_mono(&audio)?;
            let vad_model = models.join(DEFAULT_VAD_MODEL);
            cancel::check()?;
            let transcript = WhisperStt::load(models.join(DEFAULT_WHISPER_MODEL), Some(vad_model))?
                .for_whole_recordings()
                .with_required_vad()
                .with_terms(&terms)
                .transcribe(&samples, Some(lang.code()))?;
            Ok(tidy_text(&spoken_text(&transcript, lang), lang))
        })
        .await
        .map_err(|error| error.to_string())?
        .map_err(core_err)
    };
    until_cancelled(&stop, JOB_CANCELED, work).await
}

/// Stops a second transcript, if there is one.
#[tauri::command]
pub(crate) fn cancel_dictation_again(cancels: State<'_, AgainCancels>, id: String) {
    cancels.0.cancel(&id);
}
