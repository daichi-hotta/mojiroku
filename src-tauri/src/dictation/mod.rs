//! Dictation into other apps (ADR-0065): hold the shortcut, speak, release, and the text is
//! pasted at the cursor of the app in front. Or tap it twice, speak, and tap it once more.
//!
//! The text and the audio go into the history on this Mac, unless the user turned it off or types a
//! password. Neither is logged. No language model reads the text: Whisper
//! writes the punctuation, and `tidy_text` takes out fillers and settled corrections.

mod away;
mod display;
pub(crate) mod guide;
mod held_key;
pub(crate) mod history;
mod layout;
mod listener;
mod looks;
mod paste;
mod presses;
mod shapes;
mod sound;
mod voiceprint;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use mojiroku_core::dictation::{spoken_text, tidy_text};
use mojiroku_core::lang::Lang;
use mojiroku_core::models::live_transcription_models_ready;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::commands::{claim_for_dictation, load_settings, resolve_models_dir, DictationTurn};
use crate::mic;
use crate::settings::Settings;
use away::{Awake, Presence};
use display::{show, Content};
use held_key::{Change, HeldKey};
use listener::Listener;
use paste::Pasted;
use presses::{Meaning, Presses};
use sound::Pen;

const WHISPER_RATE: u32 = 16_000;
/// Whether the keys of dictation are down.
const KEY_EVENT: &str = "dictation://key";
/// A longer recording ends by itself and is pasted, also if the release never arrives.
const MAX_HELD: Duration = Duration::from_secs(5 * 60);
/// The same for a recording that goes on without the key. The display says so a minute before.
const MAX_HANDS_FREE: Duration = Duration::from_secs(20 * 60);
const LAST_MINUTE: Duration = Duration::from_secs(60);
/// A shorter press is a slip of the finger.
const MIN_SPEECH: Duration = Duration::from_millis(300);
/// A microphone that is only just opening sends silence, and so does one that is muted.
const SILENT_START: Duration = Duration::from_secs(1);
/// How often to look whether the microphone hears something.
const LOOK_AT_MICROPHONE: Duration = Duration::from_millis(10);
/// How often to look whether the user is back.
const LOOK_AT_LOCK: Duration = Duration::from_secs(1);
/// People let go of the key while the last syllable is still sounding.
const TAIL: Duration = Duration::from_millis(150);
/// A translation gives way within about a second (ADR-0062).
const TRANSLATION_GIVES_WAY: Duration = Duration::from_secs(5);
/// How often the recording checks whether it has to end without the key.
const LOOK_AROUND: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct DictationState {
    /// Tells the recording what happens to the key. Dropping it throws the recording away. `None` while
    /// nothing is recorded.
    key: Mutex<Option<mpsc::Sender<(Change, Instant)>>>,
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
    /// The Mac slept or a recording began, and the text is on the clipboard too.
    Interrupted,
    /// Nothing may be typed into the lock screen.
    Locked,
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
            (Self::Interrupted, Lang::Ja) => {
                "音声入力が途中で終わりました。文章はクリップボードにコピーしました。"
            }
            (Self::Interrupted, Lang::En) => {
                "Dictation ended early. The text was copied to the clipboard."
            }
            (Self::Locked, Lang::Ja) => {
                "画面がロックされたため、文章をクリップボードにコピーしました。"
            }
            (Self::Locked, Lang::En) => {
                "The screen was locked, so the text was copied to the clipboard."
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
/// directly where macOS has none. There a small window shows what to click.
#[tauri::command]
pub(crate) fn request_dictation_access(app: AppHandle) {
    paste::ask_for_access();
    if paste::allowed_by_hand() {
        // Waits for System Settings, so not on the main thread.
        std::thread::spawn(move || {
            guide::quit_system_settings();
            paste::open_access_settings(&app);
            guide::open(&app);
        });
    }
}

/// macOS sees a new app once the bundle ID changed (ADR-0079). A key held alone then does nothing at
/// all, so tell a user of dictation why. `done` runs after the answer, or now if there is no question.
pub(crate) fn ask_for_access_again(app: &AppHandle, done: impl FnOnce() + Send + 'static) {
    let enabled = load_settings(app).is_ok_and(|settings| settings.dictation_enabled);
    if !enabled || paste::allowed() {
        done();
        return;
    }
    let (text, allow, later) = match display_language(app) {
        Lang::Ja => (
            "macOS が mojiroku を新しいアプリとして扱うようになったため、音声入力の許可がもう一度必要です。",
            "許可する",
            "あとで",
        ),
        Lang::En => (
            "macOS now treats mojiroku as a new app, so dictation needs your permission once more.",
            "Allow",
            "Later",
        ),
    };
    let handle = app.clone();
    app.dialog()
        .message(text)
        .title("mojiroku")
        .buttons(MessageDialogButtons::OkCancelCustom(
            allow.into(),
            later.into(),
        ))
        .show(move |yes| {
            done();
            let app = handle.clone();
            if yes {
                let _ = handle.run_on_main_thread(move || request_dictation_access(app));
            }
        });
}

pub(crate) fn shortcut_plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| match event.state {
            ShortcutState::Pressed => follow(app, Change::Pressed, Instant::now()),
            ShortcutState::Released => follow(app, Change::Released, Instant::now()),
        })
        .build()
}

/// Registers the saved shortcut at startup. The settings screen says if that failed.
pub(crate) fn setup(app: &AppHandle) {
    history::open(app);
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
        guide::close(app);
        return Ok(());
    }
    if let Some(key) = HeldKey::parse(&settings.dictation_shortcut) {
        let dictation = app.clone();
        held_key::watch(app, key, move |change, at| follow(&dictation, change, at));
        return Ok(());
    }
    let shortcut = key_combination(&settings.dictation_shortcut)
        .ok_or_else(|| "error.dictation.keys".to_string())?;
    app.global_shortcut().register(shortcut).map_err(refused)
}

fn follow(app: &AppHandle, change: Change, at: Instant) {
    // The page of the first try shows the key.
    let _ = app.emit_to("main", KEY_EVENT, change == Change::Pressed);
    let state = app.state::<DictationState>();
    let mut key = state.key.lock().unwrap();
    if let Some(recording) = &*key {
        let _ = recording.send((change, at));
        return;
    }
    // While it is busy, the text before this one is not finished, and the display still says so.
    if change != Change::Pressed || state.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let (sender, changes) = mpsc::channel();
    *key = Some(sender);
    drop(key);
    let app = app.clone();
    std::thread::spawn(move || {
        // A panic must not leave dictation switched off until the next start.
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dictate(&app, at, &changes)))
                .unwrap_or(Err(Problem::Transcription));
        let content = match result {
            Ok(content) => content,
            Err(problem) => Some(Content::Message(problem.text(display_language(&app)))),
        };
        // Before the next dictation can start and show its own.
        if let Some(content) = content {
            show(&app, content);
        }
        throw_away(&app);
        let state = app.state::<DictationState>();
        state.busy.store(false, Ordering::SeqCst);
    });
}

/// Ends the recording without a text, if there is one.
fn throw_away(app: &AppHandle) {
    app.state::<DictationState>().key.lock().unwrap().take();
}

/// The key of a dictation, from the first press on.
struct Key<'a> {
    changes: &'a mpsc::Receiver<(Change, Instant)>,
    presses: Presses<fn(Instant, Instant) -> bool>,
}

impl Key<'_> {
    /// Follows the key for `time`, or until its presses mean something else.
    fn follow(&mut self, time: Duration) -> Meaning {
        let until = Instant::now() + time;
        let before = self.presses.meaning();
        loop {
            let next = self.presses.next_change().map_or(until, |at| at.min(until));
            match self
                .changes
                .recv_timeout(next.saturating_duration_since(Instant::now()))
            {
                Ok((change, at)) => self.presses.change(change, at),
                Err(mpsc::RecvTimeoutError::Timeout) => self.presses.wait(Instant::now()),
                Err(mpsc::RecvTimeoutError::Disconnected) => self.presses.throw_away(),
            }
            let meaning = self.presses.meaning();
            if meaning != before || Instant::now() >= until {
                return meaning;
            }
        }
    }

    /// Whether the presses mean a dictation. Waits until that is clear.
    fn is_dictation(&mut self) -> bool {
        while self.presses.meaning() == Meaning::Unclear {
            self.follow(LOOK_AROUND);
        }
        self.presses.meaning() != Meaning::Nothing
    }

    /// The same, but waits longer, because a slow ⌘C is no dictation either.
    fn is_surely_dictation(&mut self) -> bool {
        while !self.presses.is_sure() {
            self.follow(LOOK_AROUND);
        }
        self.is_dictation()
    }
}

/// How a recording ended.
enum End {
    /// With the key.
    Key(Instant),
    /// It took too long.
    Limit,
    /// The user went away, or another recording began.
    Interrupted,
}

/// Returns what the display shows at the end, or `None` when the key was no dictation and the display
/// of the last one may stay.
fn dictate(
    app: &AppHandle,
    pressed: Instant,
    changes: &mpsc::Receiver<(Change, Instant)>,
) -> Result<Option<Content>, Problem> {
    // Whether the user typed a password at any time between the press and the end.
    let mut has_password = history::is_password_field();
    let settings = load_settings(app).map_err(|_| Problem::Transcription)?;
    let held_key = HeldKey::parse(&settings.dictation_shortcut);
    let used: fn(Instant, Instant) -> bool = match held_key {
        Some(_) => held_key::used_in_shortcut,
        // A combination is a shortcut itself.
        None => |_, _| false,
    };
    let mut key = Key {
        changes,
        presses: Presses::new(pressed, used),
    };
    // ⌘ and ⌥ are part of so many shortcuts that nothing may appear before that. And no slip takes a
    // message away that the user still reads.
    let in_shortcuts = matches!(held_key, Some(HeldKey::RightCommand | HeldKey::RightOption));
    if (in_shortcuts || display::is_read()) && !key.is_dictation() {
        return Ok(None);
    }
    let (models_dir, permit) = match ready(app) {
        Ok(ready) => ready,
        // Anything else needs no explanation.
        Err(problem) if key.is_surely_dictation() => return Err(problem),
        Err(_) => return Ok(None),
    };
    if mic::access() == mic::Access::NotAskedYet {
        // The dialog of macOS is in front now, and until the answer every recording is silent.
        if key.is_dictation() {
            mic::ask_for_access();
        }
        return Ok(None);
    }
    let lang = Lang::from_code(settings.effective_transcribe_language());

    show(app, Content::Opening);
    // An open microphone changes the sound of Bluetooth headphones, which a slip must not do.
    if mic::is_bluetooth() && !key.is_dictation() {
        return Ok(Some(Content::Nothing));
    }
    let microphone = mic::MemoryRecording::start();
    let started = Instant::now();
    if !key.is_dictation() {
        return Ok(Some(Content::Nothing));
    }
    let microphone = microphone.map_err(|e| {
        eprintln!("dictation microphone: {e}");
        Problem::Microphone
    })?;
    let is_slip = |released: Instant| released.saturating_duration_since(started) < MIN_SPEECH;
    while !microphone.hears() && started.elapsed() < SILENT_START {
        match key.follow(LOOK_AT_MICROPHONE) {
            Meaning::Finished(at) if !is_slip(at) => return Err(Problem::NothingHeard),
            Meaning::Finished(_) | Meaning::Nothing => return Ok(Some(Content::Nothing)),
            _ => {}
        }
    }
    // A slow tap may be over by now.
    if !key.is_dictation() {
        return Ok(Some(Content::Nothing));
    }
    let first_target = paste::app_in_front(app);
    let (listening, how_to_finish, last_minute, working) = match display_language(app) {
        Lang::Ja => ("録音中", "もう一度押すと終了", "あと1分で終了", "処理中"),
        Lang::En => (
            "Listening",
            "Press again to finish",
            "1 minute left",
            "Working",
        ),
    };
    let transcribed = Arc::new(AtomicUsize::new(0));
    let progress = Arc::clone(&transcribed);
    let show_listening = |hands_free: bool| {
        let content = Content::Listening {
            word: if hands_free { how_to_finish } else { listening },
            last_minute: hands_free.then_some((MAX_HANDS_FREE - LAST_MINUTE, last_minute)),
            microphone: microphone.reader(),
            transcribed: Arc::clone(&progress),
        };
        show(app, content);
    };
    let mut hands_free = key.presses.meaning() == Meaning::HandsFree;
    show_listening(hands_free);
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
    // Until the user has heard about the history, there is none.
    let keeps_history =
        settings.dictation_history && settings.dictation_history_told && !has_password;
    let listener = std::thread::spawn(move || {
        // Waits for the listener of a recording that was thrown away. The microphone is open already.
        let mut turn = permit.lock().unwrap_or_else(PoisonError::into_inner);
        // Whisper loads only once a translation has let go of the permit.
        if !matches!(*turn, DictationTurn::Held(_))
            && (dictation.recv().is_err() || !turn.wait(TRANSLATION_GIVES_WAY))
        {
            return Err(Problem::Working);
        }
        let listener = Listener::load(audio, &models_dir, &terms, lang, keeps_history)
            .and_then(|listener| listener.listen(&spoke, &transcribed))
            .map_err(|_| Problem::Transcription)?;
        drop(turn);
        Ok((listener, permit))
    });
    // The screen would go dark and lock while the user speaks and touches nothing.
    let mut awake = hands_free.then(Awake::new);
    let presence = Presence::new();
    let mut told = false;
    let end = loop {
        let meaning = key.follow(LOOK_AROUND);
        has_password |= history::is_password_field();
        match meaning {
            Meaning::Finished(at) => break End::Key(at),
            Meaning::Nothing => return Ok(Some(Content::Nothing)),
            // After slow taps, which looked held.
            Meaning::HandsFree if !hands_free => {
                hands_free = true;
                show_listening(true);
                awake = Some(Awake::new());
            }
            _ if !key.presses.is_sure() => continue,
            _ => {}
        }
        if !told {
            told = true;
            let _ = dictating.send(());
        }
        // Only an error ends the listener before the recording, for example when the permit did not
        // come. The user must not speak on for nothing.
        if listener.is_finished() {
            return Err(match listener.join() {
                Ok(Err(problem)) => problem,
                _ => Problem::Transcription,
            });
        }
        if presence.is_away() || recording(app) {
            break End::Interrupted;
        }
        let limit = if hands_free { MAX_HANDS_FREE } else { MAX_HELD };
        if started.elapsed() > limit {
            break End::Limit;
        }
    };
    if matches!(end, End::Key(at) if is_slip(at)) {
        return Ok(Some(Content::Nothing));
    }
    // From here on the key starts nothing and ends nothing.
    throw_away(app);
    drop(awake);
    // Also when the release came before, or the join below would wait forever.
    let _ = dictating.send(());
    std::thread::sleep(TAIL);
    microphone.finish();
    let _ = speaking.send(());
    let (target, problem) = match end {
        // The text belongs to the app the user was looking at when they finished speaking.
        End::Key(_) => (paste::app_in_front(app), Problem::Copied),
        // They may have left long ago.
        End::Limit => (first_target, Problem::Copied),
        End::Interrupted => (None, Problem::Interrupted),
    };
    show(app, Content::Working(working));
    // Only now, so that the microphone does not hear it.
    drop(pen);

    let (listener, permit) = listener.join().map_err(|_| Problem::Transcription)??;
    // This also takes Whisper out of the memory.
    let (transcript, samples) = listener.finish().map_err(|_| Problem::Transcription)?;
    // Other work must not wait until the user is back at a locked Mac.
    drop(permit);
    let spoken = spoken_text(&transcript, lang);
    if spoken.is_empty() {
        return Err(Problem::NothingHeard);
    }
    let text = tidy_text(&spoken, lang);
    has_password |= history::is_password_field();
    let Pasted {
        is_typed,
        in_password_field,
    } = paste::paste(app, text.clone(), target);
    // The text went where the user is now, which may be a password too. And they may have turned the
    // history off.
    has_password |= in_password_field;
    let samples = samples
        .filter(|_| !has_password && load_settings(app).is_ok_and(|now| now.dictation_history));
    if let Some(samples) = samples {
        let front_app = target.or(first_target).and_then(paste::app_name);
        history::save(app, front_app, lang, text, is_typed, samples);
    }
    if is_typed {
        return Ok(Some(Content::Done));
    }
    if away::is_locked() {
        // Nobody would read the message now.
        show(app, Content::Nothing);
        while away::is_locked() {
            std::thread::sleep(LOOK_AT_LOCK);
        }
        return Err(Problem::Locked);
    }
    Err(problem)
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
