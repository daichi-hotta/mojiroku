//! Dictation into other apps (ADR-0065): hold the shortcut, speak, release, and the text is
//! pasted at the cursor of the app in front.
//!
//! Neither the audio nor the text is saved or logged. The local summary model takes out fillers
//! when it is on disk; without it, or when its text does not say the same, the transcript is
//! pasted as it is.

mod cleaner;
mod paste;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mojiroku_core::dictation::{checked_text, spoken_text};
use mojiroku_core::lang::Lang;
use mojiroku_core::models::{
    live_transcription_models_ready, DEFAULT_VAD_MODEL, DEFAULT_WHISPER_MODEL,
};
use mojiroku_core::stt::{SttEngine, WhisperStt};
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::{oneshot, SemaphorePermit};

use crate::commands::{
    load_settings, resolve_models_dir, transcription::cached_summary_model_path,
    try_acquire_live_job,
};
use crate::mic;
use crate::settings::Settings;
use cleaner::Cleaner;

const WHISPER_RATE: u32 = 16_000;
/// A longer recording ends by itself and is pasted, also if the release never arrives.
const MAX_SPEECH: Duration = Duration::from_secs(5 * 60);
/// A shorter press is a slip of the finger.
const MIN_SPEECH: Duration = Duration::from_millis(300);
/// People let go of the key while the last syllable is still sounding.
const TAIL: Duration = Duration::from_millis(150);
/// With this much memory the summary model loads beside Whisper while the user speaks. Smaller
/// Macs load it after Whisper is gone (ADR-0021).
const LOAD_TOGETHER_BYTES: u64 = 32 * 1024 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct DictationState {
    /// Ends the recording. Takes the time of the release. Dropping it throws the recording away.
    /// `None` while nothing is recorded.
    stop: Mutex<Option<mpsc::Sender<Instant>>>,
    /// Set from the key press until the text is pasted: one dictation at a time.
    busy: AtomicBool,
    preparation: Mutex<Option<Preparation>>,
}

/// The model reads its instructions for the next dictation. Nobody waits for this, so other work can
/// end it.
struct Preparation {
    /// Dropping it ends the preparation.
    stop: oneshot::Sender<()>,
    thread: JoinHandle<()>,
}

/// Lets the model finish its preparation while the user goes on. Holds the permit for heavy work
/// until the model has ended.
fn prepare(app: &AppHandle, mut cleaner: Cleaner, permit: SemaphorePermit<'static>) {
    let (stop, stopped) = oneshot::channel();
    let thread = std::thread::spawn(move || {
        cleaner.wait_until_ready(stopped);
        drop(cleaner);
        drop(permit);
    });
    let state = app.state::<DictationState>();
    *state.preparation.lock().unwrap() = Some(Preparation { stop, thread });
}

/// Ends the preparation, so that the permit is free for work that the user waits for.
pub(crate) fn stop_preparing(app: &AppHandle) {
    let state = app.state::<DictationState>();
    let preparation = state.preparation.lock().unwrap().take();
    if let Some(Preparation { stop, thread }) = preparation {
        drop(stop);
        let _ = thread.join();
    }
}

/// Why no text was typed, or not where the user expected it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Problem {
    NoAccess,
    NoModel,
    Recording,
    Working,
    Microphone,
    NoMicrophoneAccess,
    Transcription,
    /// The app in front changed, so the text is on the clipboard instead.
    Copied,
}

impl Problem {
    fn text(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::NoAccess, Lang::Ja) => {
                "ほかのアプリに入力する許可がありません。mojiroku の設定の「音声入力」で許可してください。"
            }
            (Self::NoAccess, Lang::En) => {
                "mojiroku may not type into other apps yet. Allow it in its settings, under Dictation."
            }
            (Self::NoModel, Lang::Ja) => {
                "文字起こしのモデルがありません。設定の「AIモデル」で取得してください。"
            }
            (Self::NoModel, Lang::En) => {
                "The transcription model is missing. Get it in Settings, under AI models."
            }
            (Self::Recording, Lang::Ja) => "録音中は音声入力を使えません。",
            (Self::Recording, Lang::En) => "Dictation is not available while recording.",
            (Self::Working, Lang::Ja) => {
                "文字起こしや議事録の処理中です。終わってから、もう一度お試しください。"
            }
            (Self::Working, Lang::En) => {
                "mojiroku is busy with a transcript or minutes. Try again when it is done."
            }
            (Self::Microphone, Lang::Ja) => "マイクを使えませんでした。",
            (Self::Microphone, Lang::En) => "The microphone could not be used.",
            (Self::NoMicrophoneAccess, Lang::Ja) => {
                "マイクを使う許可がありません。システム設定の「プライバシーとセキュリティ」の「マイク」で許可してください。"
            }
            (Self::NoMicrophoneAccess, Lang::En) => {
                "mojiroku may not use the microphone. Allow it in System Settings, under Privacy & Security > Microphone."
            }
            (Self::Transcription, Lang::Ja) => "文字起こしに失敗しました。",
            (Self::Transcription, Lang::En) => "The transcription failed.",
            (Self::Copied, Lang::Ja) => {
                "アプリが切り替わったため、文章をクリップボードにコピーしました。"
            }
            (Self::Copied, Lang::En) => {
                "The app in front changed, so the text was copied to the clipboard."
            }
        }
    }
}

/// What the settings screen shows next to the switch.
#[derive(serde::Serialize)]
pub(crate) struct DictationStatus {
    /// The saved shortcut works. It does not if macOS refused it when mojiroku started.
    shortcut: bool,
    /// macOS lets mojiroku paste into every other app.
    accessibility: bool,
    /// macOS shows no dialog for it. The user has to add mojiroku to a list.
    access_by_hand: bool,
    /// The user has not forbidden the microphone.
    microphone: bool,
    speech_model: bool,
    /// Without it the text is pasted as it was transcribed.
    cleanup_model: bool,
}

#[tauri::command]
pub(crate) fn dictation_status(app: AppHandle) -> Result<DictationStatus, String> {
    let models_dir = resolve_models_dir(&app)?;
    Ok(DictationStatus {
        shortcut: registered(&app, &load_settings(&app)?),
        accessibility: paste::allowed(),
        access_by_hand: paste::allowed_by_hand(),
        microphone: mic::access() != mic::Access::Denied,
        speech_model: live_transcription_models_ready(&models_dir),
        cleanup_model: cached_summary_model_path(&app, &models_dir)?.is_some(),
    })
}

/// Leads the user to the list of apps that may type into others: with the dialog of macOS, or
/// directly where macOS has none.
#[tauri::command]
pub(crate) fn request_dictation_access(app: AppHandle) {
    paste::ask_for_access();
    paste::open_access_settings(&app);
}

pub(crate) fn shortcut_plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| match event.state {
            ShortcutState::Pressed => press(app),
            ShortcutState::Released => release(app),
        })
        .build()
}

/// Registers the saved shortcut at startup. The settings screen says if that failed.
pub(crate) fn setup(app: &AppHandle) {
    let Ok(settings) = load_settings(app) else {
        return;
    };
    if let Err(e) = register(app, &settings) {
        eprintln!("dictation shortcut not registered: {e}");
    }
}

/// Applies the dictation settings. On an error the old shortcut keeps working.
pub(crate) fn change_shortcut(
    app: &AppHandle,
    old: &Settings,
    new: &Settings,
) -> Result<(), String> {
    if old.dictation_enabled == new.dictation_enabled
        && old.dictation_shortcut == new.dictation_shortcut
    {
        // The keys may be free again since the start. Other settings are saved here too, so this
        // must not fail.
        if new.dictation_enabled && !registered(app, new) {
            let _ = register(app, new);
        }
        return Ok(());
    }
    register(app, new).inspect_err(|_| {
        let _ = register(app, old);
    })
}

/// Lets the model read its instructions before the first dictation, if a change of the settings
/// calls for it. The model keeps what it made of them. Reading them can take longer than the user
/// waits for a text.
pub(crate) fn settings_saved(app: &AppHandle, old: Option<&Settings>, new: &Settings) {
    let cleans_with = |settings: &Settings| {
        settings.dictation_enabled.then(|| {
            (
                settings.effective_transcribe_language().to_owned(),
                settings.requested_local_summary_model().map(str::to_owned),
            )
        })
    };
    if !new.dictation_enabled || old.and_then(cleans_with) == cleans_with(new) {
        return;
    }
    if mic::access() == mic::Access::NotAskedYet {
        mic::ask_for_access();
    }
    let lang = Lang::from_code(new.effective_transcribe_language());
    let app = app.clone();
    std::thread::spawn(move || {
        let model = resolve_models_dir(&app)
            .and_then(|models_dir| cached_summary_model_path(&app, &models_dir));
        let Ok(Some(model)) = model else {
            return;
        };
        if recording(&app) {
            return;
        }
        stop_preparing(&app);
        // If other work holds the permit, the first dictation does this.
        let Some(permit) = try_acquire_live_job() else {
            return;
        };
        if let Some(cleaner) = Cleaner::start(&app, &model, lang) {
            prepare(&app, cleaner, permit);
        }
    });
}

fn registered(app: &AppHandle, settings: &Settings) -> bool {
    settings
        .dictation_shortcut
        .parse::<Shortcut>()
        .is_ok_and(|keys| app.global_shortcut().is_registered(keys))
}

fn register(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let refused = |_| "error.dictation.shortcut".to_string();
    // The release of the old keys will not arrive any more.
    app.state::<DictationState>().stop.lock().unwrap().take();
    // No shortcut other than this one is registered.
    app.global_shortcut().unregister_all().map_err(refused)?;
    if !settings.dictation_enabled {
        return Ok(());
    }
    let shortcut: Shortcut = settings
        .dictation_shortcut
        .parse()
        .map_err(|_| "error.dictation.shortcut".to_string())?;
    app.global_shortcut().register(shortcut).map_err(refused)
}

fn press(app: &AppHandle) {
    let state = app.state::<DictationState>();
    if state.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let (stop, stopped) = mpsc::channel();
    *state.stop.lock().unwrap() = Some(stop);
    let app = app.clone();
    std::thread::spawn(move || {
        // A panic must not leave dictation switched off until the next start.
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dictate(&app, &stopped)))
                .unwrap_or(Err(Problem::Transcription));
        show_in_menu_bar(&app, None);
        let state = app.state::<DictationState>();
        state.stop.lock().unwrap().take();
        state.busy.store(false, Ordering::SeqCst);
        if let Err(problem) = result {
            notify(&app, problem);
        }
    });
}

fn release(app: &AppHandle) {
    let stop = app.state::<DictationState>().stop.lock().unwrap().take();
    if let Some(stop) = stop {
        let _ = stop.send(Instant::now());
    }
}

fn dictate(app: &AppHandle, stopped: &mpsc::Receiver<Instant>) -> Result<(), Problem> {
    if !paste::allowed() {
        paste::ask_for_access();
        return Err(Problem::NoAccess);
    }
    let settings = load_settings(app).map_err(|_| Problem::Transcription)?;
    let models_dir = resolve_models_dir(app).map_err(|_| Problem::NoModel)?;
    if !live_transcription_models_ready(&models_dir) {
        return Err(Problem::NoModel);
    }
    if recording(app) {
        return Err(Problem::Recording);
    }
    match mic::access() {
        mic::Access::Allowed => {}
        mic::Access::Denied => return Err(Problem::NoMicrophoneAccess),
        // The dialog of macOS is in front now, and until the answer every recording is silent.
        mic::Access::NotAskedYet => {
            mic::ask_for_access();
            return Ok(());
        }
    }
    stop_preparing(app);
    // Held until the summary model has ended: declared first, dropped last.
    let permit = try_acquire_live_job().ok_or(Problem::Working)?;
    let lang = Lang::from_code(settings.effective_transcribe_language());

    let microphone = mic::MemoryRecording::start().map_err(|e| {
        eprintln!("dictation microphone: {e}");
        Problem::Microphone
    })?;
    let started = Instant::now();
    let first_target = paste::app_in_front(app);
    show_in_menu_bar(app, Some("●"));

    // Load the models while the user speaks.
    let model = cached_summary_model_path(app, &models_dir).ok().flatten();
    let start_cleaner = || Cleaner::start(app, model.as_deref()?, lang);
    let together = mojiroku_core::hardware::total_memory_bytes()
        .is_some_and(|bytes| bytes >= LOAD_TOGETHER_BYTES);
    let early_cleaner = together.then(start_cleaner).flatten();
    let recorded = std::thread::scope(|scope| {
        // On its own thread, so that the microphone closes at the release and not after the load.
        let whisper = scope.spawn(|| {
            WhisperStt::load(
                models_dir.join(DEFAULT_WHISPER_MODEL),
                Some(models_dir.join(DEFAULT_VAD_MODEL)),
            )
        });
        let released = match stopped.recv_timeout(MAX_SPEECH) {
            Ok(released) => Some(released),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        };
        if released.is_some_and(|at| at.saturating_duration_since(started) < MIN_SPEECH) {
            return None;
        }
        std::thread::sleep(TAIL);
        let pcm = microphone.finish(WHISPER_RATE);
        // The text belongs to the app the user was looking at when they finished speaking. If the
        // release never came, they may have left long ago, for example by locking the screen.
        let target = match released {
            Some(_) => paste::app_in_front(app),
            None => first_target,
        };
        show_in_menu_bar(app, Some("…"));
        Some((whisper.join(), pcm, target))
    });
    let Some((whisper, pcm, target)) = recorded else {
        return Ok(());
    };

    let whisper = whisper
        .map_err(|_| Problem::Transcription)?
        .map_err(|_| Problem::Transcription)?
        .with_required_vad()
        .with_terms(&settings.dictionary);
    let transcript = whisper
        .transcribe(&pcm, Some(lang.code()))
        .map_err(|_| Problem::Transcription)?;
    drop(whisper);
    let spoken = spoken_text(&transcript, lang);
    if spoken.is_empty() {
        return Ok(());
    }
    // Ended after the paste, because that waits for the end of its process.
    let mut cleaner = early_cleaner.or_else(start_cleaner);
    let text = cleaner
        .as_mut()
        .and_then(|cleaner| cleaner.clean(&spoken))
        .and_then(|cleaned| checked_text(&spoken, &cleaned, lang))
        .unwrap_or(spoken);
    let pasted = paste::paste(app, text, target);
    if let Some(cleaner) = cleaner {
        // If the model was too late for this text, it is ready in time for the next one.
        prepare(app, cleaner, permit);
    }
    if pasted {
        Ok(())
    } else {
        Err(Problem::Copied)
    }
}

/// A meeting or a microphone recording is running.
fn recording(app: &AppHandle) -> bool {
    app.state::<mic::MicState>().0.lock().unwrap().is_some()
        || app
            .state::<crate::system_audio::SystemAudioState>()
            .0
            .lock()
            .unwrap()
            .is_some()
}

/// Text beside the menu bar icon: recording or working.
fn show_in_menu_bar(app: &AppHandle, text: Option<&str>) {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_title(text);
    }
}

fn notify(app: &AppHandle, problem: Problem) {
    let lang = load_settings(app)
        .map(|s| Lang::from_code(s.effective_language()))
        .unwrap_or_default();
    let title = match lang {
        Lang::Ja => "音声入力",
        Lang::En => "Dictation",
    };
    let _ = app
        .notification()
        .builder()
        .title(title)
        .body(problem.text(lang))
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names in the settings screen and in settings.json have to parse, or the switch
    /// could never be turned on.
    #[test]
    fn offered_shortcuts_parse() {
        for keys in ["Control+Shift+Space", "Alt+Space", "Alt+Shift+KeyD"] {
            assert!(keys.parse::<Shortcut>().is_ok(), "{keys}");
        }
        let default = Settings::default().dictation_shortcut;
        assert!(default.parse::<Shortcut>().is_ok(), "{default}");
        assert!("".parse::<Shortcut>().is_err());
    }
}
