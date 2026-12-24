//! Dictation into other apps (ADR-0065): hold the shortcut, speak, release, and the text is
//! pasted at the cursor of the app in front.
//!
//! Neither the audio nor the text is saved or logged. No language model reads the text: Whisper
//! writes the punctuation, and `tidy_text` takes out fillers and settled corrections.

mod display;
mod held_key;
mod listener;
mod paste;
mod shapes;
mod sound;
mod voiceprint;

use std::cell::LazyCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use mojiroku_core::dictation::{spoken_text, tidy_text};
use mojiroku_core::lang::Lang;
use mojiroku_core::models::live_transcription_models_ready;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::commands::{claim_for_dictation, load_settings, resolve_models_dir, DictationTurn};
use crate::mic;
use crate::settings::Settings;
use display::{show, Content};
use held_key::{Change, HeldKey};
use listener::Listener;
use sound::Pen;

const WHISPER_RATE: u32 = 16_000;
/// A longer recording ends by itself and is pasted, also if the release never arrives.
const MAX_SPEECH: Duration = Duration::from_secs(5 * 60);
/// A shorter press is a slip of the finger.
const MIN_SPEECH: Duration = Duration::from_millis(300);
/// A key of its own is also part of shortcuts such as ⌘C, and fn has other uses too. Such a press ends
/// without a sound or a message.
const HOLD: Duration = Duration::from_millis(200);
/// A microphone that is only just opening sends silence, and so does one that is muted.
const SILENT_START: Duration = Duration::from_secs(1);
/// How often to look whether the microphone hears something.
const LOOK_AT_MICROPHONE: Duration = Duration::from_millis(10);
/// People let go of the key while the last syllable is still sounding.
const TAIL: Duration = Duration::from_millis(150);
/// A translation gives way within about a second (ADR-0062).
const TRANSLATION_GIVES_WAY: Duration = Duration::from_secs(5);
/// How often the recording checks whether the listener gave up.
const LOOK_AT_LISTENER: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct DictationState {
    /// Ends the recording. Takes the time of the release. Dropping it throws the recording away.
    /// `None` while nothing is recorded.
    stop: Mutex<Option<mpsc::Sender<Instant>>>,
    /// Set from the key press until the text is pasted: one dictation at a time.
    busy: AtomicBool,
    /// Whisper may still be loading for a recording that was thrown away, such as a slow ⌘C. The
    /// next dictation shares its permit and does not call the Mac busy.
    permit: Mutex<Weak<SharedPermit>>,
}

/// Locked by the one listener that works, so that Whisper is never in the memory twice.
type SharedPermit = Mutex<DictationTurn>;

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
    /// The microphone is quiet, or nobody spoke.
    NothingHeard,
    /// The app in front changed, so the text is on the clipboard instead.
    Copied,
}

impl Problem {
    fn text(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::NoAccess, Lang::Ja) => {
                "ほかのアプリに入力する許可がありません。mojiroku の「音声入力」のページで許可してください。"
            }
            (Self::NoAccess, Lang::En) => {
                "mojiroku may not type into other apps yet. Allow it on the Dictation page of mojiroku."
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
                "文字起こし、議事録、翻訳などの処理中です。終わってから、もう一度お試しください。"
            }
            (Self::Working, Lang::En) => {
                "mojiroku is busy with a transcript, minutes or a translation. Try again when it is done."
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
            (Self::NothingHeard, Lang::Ja) => "声を聞き取れませんでした。",
            (Self::NothingHeard, Lang::En) => "No speech was heard.",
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
            ShortcutState::Pressed => press(app, Instant::now()),
            ShortcutState::Released => release(app, Instant::now()),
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
    })?;
    if new.dictation_enabled && mic::access() == mic::Access::NotAskedYet {
        mic::ask_for_access();
    }
    Ok(())
}

fn registered(app: &AppHandle, settings: &Settings) -> bool {
    // Nobody can take a single key away.
    HeldKey::parse(&settings.dictation_shortcut).is_some()
        || key_combination(&settings.dictation_shortcut)
            .is_some_and(|keys| app.global_shortcut().is_registered(keys))
}

/// Keys to hold together. Not those that type a letter, or that belong to the app in front: ⌘V alone
/// would start the next dictation with every paste.
fn key_combination(shortcut: &str) -> Option<Shortcut> {
    let keys: Shortcut = shortcut.parse().ok()?;
    let function_key = keys
        .key
        .to_string()
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    let free = function_key
        || keys.mods.intersects(Modifiers::CONTROL | Modifiers::ALT)
        || keys.mods.contains(Modifiers::SUPER | Modifiers::SHIFT);
    free.then_some(keys)
}

fn register(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let refused = |_| "error.dictation.shortcut".to_string();
    // The release of the old keys will not arrive any more.
    throw_away(app);
    held_key::stop_watching(app);
    // No shortcut other than this one is registered.
    app.global_shortcut().unregister_all().map_err(refused)?;
    if !settings.dictation_enabled {
        return Ok(());
    }
    if let Some(key) = HeldKey::parse(&settings.dictation_shortcut) {
        let dictation = app.clone();
        held_key::watch(app, key, move |change, at| match change {
            Change::Pressed => press(&dictation, at),
            Change::Released => release(&dictation, at),
            Change::Shortcut => throw_away(&dictation),
        });
        return Ok(());
    }
    let shortcut = key_combination(&settings.dictation_shortcut)
        .ok_or_else(|| "error.dictation.keys".to_string())?;
    app.global_shortcut().register(shortcut).map_err(refused)
}

fn press(app: &AppHandle, at: Instant) {
    let state = app.state::<DictationState>();
    if state.busy.swap(true, Ordering::SeqCst) {
        // The text before this one is not finished, and the display still says so.
        return;
    }
    let (stop, stopped) = mpsc::channel();
    *state.stop.lock().unwrap() = Some(stop);
    let app = app.clone();
    std::thread::spawn(move || {
        // A panic must not leave dictation switched off until the next start.
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dictate(&app, at, &stopped)))
                .unwrap_or(Err(Problem::Transcription));
        let content = match result {
            Ok(content) => content,
            Err(problem) => Some(Content::Message(problem.text(display_language(&app)))),
        };
        // Before the next dictation can start and show its own.
        if let Some(content) = content {
            show(&app, content);
        }
        let state = app.state::<DictationState>();
        state.stop.lock().unwrap().take();
        state.busy.store(false, Ordering::SeqCst);
    });
}

fn release(app: &AppHandle, at: Instant) {
    let stop = app.state::<DictationState>().stop.lock().unwrap().take();
    if let Some(stop) = stop {
        let _ = stop.send(at);
    }
}

/// Ends the recording without a text.
fn throw_away(app: &AppHandle) {
    app.state::<DictationState>().stop.lock().unwrap().take();
}

/// Why a wait for the release ended without one.
type NoRelease = mpsc::RecvTimeoutError;

/// Returns what the display shows at the end, or `None` when the key was no dictation and the display
/// of the last one may stay.
fn dictate(
    app: &AppHandle,
    pressed: Instant,
    stopped: &mpsc::Receiver<Instant>,
) -> Result<Option<Content>, Problem> {
    let settings = load_settings(app).map_err(|_| Problem::Transcription)?;
    let key = HeldKey::parse(&settings.dictation_shortcut);
    let held_alone = key.is_some();
    // Waits for the release until `time` after the press. In that time a key of its own may turn out
    // to belong to a shortcut.
    let released_within = |time: Duration| {
        let released = stopped.recv_timeout(time.saturating_sub(pressed.elapsed()));
        // The microphone may have taken longer to open than `time`, and a later key is a slip.
        let up = *released.as_ref().unwrap_or(&Instant::now());
        let up = up.min(pressed + time);
        match held_key::used_in_shortcut(pressed, up) {
            true => Err(NoRelease::Disconnected),
            false => released,
        }
    };
    // The first look at it waits until `HOLD` is over.
    let slip = LazyCell::new(|| held_alone && released_within(HOLD) != Err(NoRelease::Timeout));
    // ⌘ and ⌥ are part of so many shortcuts that nothing may appear before that. And no slip takes a
    // message away that the user still reads.
    let in_shortcuts = matches!(key, Some(HeldKey::RightCommand | HeldKey::RightOption));
    if (in_shortcuts || display::is_read()) && *slip {
        return Ok(None);
    }
    let (models_dir, permit) = match ready(app) {
        Ok(ready) => ready,
        // Neither a slip nor a slow ⌘C is a dictation, so they need no explanation.
        Err(_)
            if *slip
                || held_alone
                    && released_within(held_key::SHORTCUT) == Err(NoRelease::Disconnected) =>
        {
            return Ok(None);
        }
        Err(problem) => return Err(problem),
    };
    if mic::access() == mic::Access::NotAskedYet {
        // The dialog of macOS is in front now, and until the answer every recording is silent.
        if !*slip {
            mic::ask_for_access();
        }
        return Ok(None);
    }
    let lang = Lang::from_code(settings.effective_transcribe_language());

    show(app, Content::Opening);
    // An open microphone changes the sound of Bluetooth headphones, which a slip must not do.
    if mic::is_bluetooth() && *slip {
        return Ok(Some(Content::Nothing));
    }
    let microphone = match mic::MemoryRecording::start() {
        Ok(microphone) => microphone,
        Err(_) if *slip => return Ok(Some(Content::Nothing)),
        Err(e) => {
            eprintln!("dictation microphone: {e}");
            return Err(Problem::Microphone);
        }
    };
    let started = Instant::now();
    if *slip {
        return Ok(Some(Content::Nothing));
    }
    let too_short = |up: Instant| up.saturating_duration_since(started) < MIN_SPEECH;
    while !microphone.hears() && started.elapsed() < SILENT_START {
        match stopped.recv_timeout(LOOK_AT_MICROPHONE) {
            Err(NoRelease::Timeout) => {}
            Ok(up)
                if !too_short(up) && !(held_alone && held_key::used_in_shortcut(pressed, up)) =>
            {
                return Err(Problem::NothingHeard);
            }
            _ => return Ok(Some(Content::Nothing)),
        }
    }
    let first_target = paste::app_in_front(app);
    let (listening, working) = match display_language(app) {
        Lang::Ja => ("録音中", "処理中"),
        Lang::En => ("Listening", "Working"),
    };
    let transcribed = Arc::new(AtomicUsize::new(0));
    let progress = Arc::clone(&transcribed);
    show(
        app,
        Content::Listening(listening, microphone.reader(), progress),
    );
    // Also leaves the paper at every return below, when the recording is thrown away.
    let pen = settings.dictation_sounds.then(|| Pen::down(app));

    // On its own thread, so that the microphone closes at the release and not after the work.
    // Dropping `speaking` without a word throws the recording away. The permit goes with the listener,
    // because it is needed until Whisper has left the memory.
    let (speaking, spoke) = mpsc::channel::<()>();
    // Only a press that is no shortcut and not too short waits for the permit, and so stops a
    // translation. Dropping `dictating` without a word means it was neither.
    let (dictating, dictation) = mpsc::channel::<()>();
    let (audio, terms) = (microphone.reader(), settings.dictionary);
    let listener = std::thread::spawn(move || {
        // Waits for the listener of a recording that was thrown away. The microphone is open already.
        let mut turn = permit.lock().unwrap_or_else(PoisonError::into_inner);
        // Whisper loads only once a translation has let go of the permit.
        if !matches!(*turn, DictationTurn::Held(_))
            && (dictation.recv().is_err() || !turn.wait(TRANSLATION_GIVES_WAY))
        {
            return Err(Problem::Working);
        }
        let listener = Listener::load(&models_dir, &terms, lang)
            .and_then(|listener| listener.listen(&audio, &spoke, &transcribed))
            .map_err(|_| Problem::Transcription)?;
        drop(turn);
        Ok((listener, permit))
    });
    let released = match held_alone {
        true => released_within(held_key::SHORTCUT),
        false => stopped.recv_timeout(MIN_SPEECH.saturating_sub(started.elapsed())),
    };
    let released = match released {
        Err(NoRelease::Timeout) => {
            let _ = dictating.send(());
            let until = Instant::now() + MAX_SPEECH;
            loop {
                let left = until.saturating_duration_since(Instant::now());
                match stopped.recv_timeout(left.min(LOOK_AT_LISTENER)) {
                    // Only an error ends the listener before the release, for example when the
                    // permit did not come. The user must not speak on for nothing.
                    Err(NoRelease::Timeout) if listener.is_finished() => {
                        return Err(match listener.join() {
                            Ok(Err(problem)) => problem,
                            _ => Problem::Transcription,
                        });
                    }
                    Err(NoRelease::Timeout) if !left.is_zero() => {}
                    released => break released,
                }
            }
        }
        released => released,
    };
    let released = match released {
        Ok(released) => Some(released),
        Err(NoRelease::Timeout) => None,
        Err(NoRelease::Disconnected) => return Ok(Some(Content::Nothing)),
    };
    if released.is_some_and(too_short) {
        return Ok(Some(Content::Nothing));
    }
    // Also when the release came before, or the join below would wait forever.
    let _ = dictating.send(());
    std::thread::sleep(TAIL);
    let pcm = microphone.finish(WHISPER_RATE);
    let _ = speaking.send(());
    // The text belongs to the app the user was looking at when they finished speaking. If the
    // release never came, they may have left long ago, for example by locking the screen.
    let target = match released {
        Some(_) => paste::app_in_front(app),
        None => first_target,
    };
    show(app, Content::Working(working));
    // Only now, so that the microphone does not hear it.
    drop(pen);

    let (listener, _permit) = listener.join().map_err(|_| Problem::Transcription)??;
    // This also takes Whisper out of the memory.
    let transcript = listener.finish(&pcm).map_err(|_| Problem::Transcription)?;
    let spoken = spoken_text(&transcript, lang);
    if spoken.is_empty() {
        return Err(Problem::NothingHeard);
    }
    if paste::paste(app, tidy_text(&spoken, lang), target) {
        Ok(Some(Content::Done))
    } else {
        Err(Problem::Copied)
    }
}

/// The folder of the models and the permit for heavy work, if a dictation can start now.
fn ready(app: &AppHandle) -> Result<(PathBuf, Arc<SharedPermit>), Problem> {
    if !paste::allowed() {
        paste::ask_for_access();
        return Err(Problem::NoAccess);
    }
    let models_dir = resolve_models_dir(app).map_err(|_| Problem::NoModel)?;
    if !live_transcription_models_ready(&models_dir) {
        return Err(Problem::NoModel);
    }
    if recording(app) {
        return Err(Problem::Recording);
    }
    if mic::access() == mic::Access::Denied {
        return Err(Problem::NoMicrophoneAccess);
    }
    let state = app.state::<DictationState>();
    let mut shared = state.permit.lock().unwrap();
    let permit = match shared.upgrade() {
        Some(permit) => permit,
        // A translation gives way while the user speaks (ADR-0062). Other work does not.
        None => Arc::new(Mutex::new(claim_for_dictation().ok_or(Problem::Working)?)),
    };
    *shared = Arc::downgrade(&permit);
    Ok((models_dir, permit))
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

fn display_language(app: &AppHandle) -> Lang {
    load_settings(app)
        .map(|s| Lang::from_code(s.effective_language()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names in the settings screen and in settings.json have to parse, or the switch
    /// could never be turned on.
    #[test]
    fn offered_keys_parse() {
        let default = Settings::default().dictation_shortcut;
        for key in [default.as_str(), "MetaRight", "AltRight", "Fn"] {
            assert!(HeldKey::parse(key).is_some(), "{key}");
        }
        for keys in [
            "Control+Shift+Space",
            "Alt+Space",
            "Shift+Super+Digit2",
            "F6",
        ] {
            assert!(key_combination(keys).is_some(), "{keys}");
        }
        for keys in ["", "KeyD", "Shift+KeyD", "Super+KeyV", "MetaLeft"] {
            assert!(key_combination(keys).is_none(), "{keys}");
        }
    }
}
