//! The key combinations that the system gives to the app while another one is in front: one is held for
//! dictation (ADR-0065), one starts and stops a recording.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::settings::Settings;
use crate::{dictation, tray};

const REFUSED: &str = "error.dictation.shortcut";

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Purpose {
    Dictation,
    Recording,
}

/// What is registered for dictation and for recording.
static REGISTERED: Mutex<[Option<Shortcut>; 2]> = Mutex::new([None; 2]);

/// The settings screen waits for the keys that the user wants to choose.
static ASKED: AtomicBool = AtomicBool::new(false);

pub(crate) fn ask_for_keys(ask: bool) {
    ASKED.store(ask, Ordering::Relaxed);
}

/// The system does not show the web view keys that are registered, so the settings screen would not learn
/// of them, and they would record or dictate. In another app they work as ever.
pub(crate) fn answers_the_settings(app: &AppHandle) -> bool {
    ASKED.load(Ordering::Relaxed)
        && app
            .get_webview_window("main")
            .is_some_and(|main| main.is_focused().unwrap_or(false))
}

/// The keys as the settings screen and settings.json write them.
fn notation(keys: &Shortcut) -> String {
    [
        (Modifiers::CONTROL, "Control+"),
        (Modifiers::ALT, "Alt+"),
        (Modifiers::SHIFT, "Shift+"),
        (Modifiers::SUPER, "Super+"),
    ]
    .iter()
    .filter(|(modifier, _)| keys.mods.contains(*modifier))
    .map(|(_, name)| *name)
    .collect::<String>()
        + &keys.key.to_string()
}

fn registered() -> [Option<Shortcut>; 2] {
    *REGISTERED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn note(purpose: Purpose, keys: Option<Shortcut>) {
    REGISTERED.lock().unwrap_or_else(PoisonError::into_inner)[purpose as usize] = keys;
}

pub(crate) fn plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, keys, event| {
            let [dictates, records] = registered();
            let pressed = event.state == ShortcutState::Pressed;
            let ends = dictates.as_ref() == Some(keys) && dictation::runs(app);
            if pressed && !ends && answers_the_settings(app) {
                let _ = app.emit("shortcuts://pressed", notation(keys));
            } else if dictates.as_ref() == Some(keys) {
                dictation::follow_keys(app, pressed, Instant::now());
            } else if records.as_ref() == Some(keys) && pressed {
                tray::toggle_recording(app);
            }
        })
        .build()
}

pub(crate) fn has(purpose: Purpose, keys: Shortcut) -> bool {
    registered()[purpose as usize] == Some(keys)
}

/// Registers these keys in place of the ones before. On an error none are left for this purpose.
pub(crate) fn replace(
    app: &AppHandle,
    purpose: Purpose,
    keys: Option<Shortcut>,
) -> Result<(), String> {
    let refused = |_| REFUSED.to_string();
    if let Some(before) = registered()[purpose as usize] {
        app.global_shortcut().unregister(before).map_err(refused)?;
        note(purpose, None);
    }
    let Some(keys) = keys else {
        return Ok(());
    };
    if registered().contains(&Some(keys)) {
        return Err(REFUSED.into());
    }
    app.global_shortcut().register(keys).map_err(refused)?;
    note(purpose, Some(keys));
    Ok(())
}

/// Keys to hold together. Not those that type a letter, or that belong to the app in front: ⌘V alone
/// would start the next dictation with every paste. On Windows Ctrl or Alt with one key belong to the
/// app, so they need another one. Ctrl+Alt is AltGr there, which types a letter with some keys of some
/// keyboards (ADR-0093).
pub(crate) fn key_combination(shortcut: &str) -> Option<Shortcut> {
    let keys: Shortcut = shortcut.parse().ok()?;
    let function_key = keys
        .key
        .to_string()
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    let free = match cfg!(windows) {
        true => match keys.mods.iter().count() {
            0 => function_key,
            others => others > 1,
        },
        false => {
            function_key
                || keys.mods.intersects(Modifiers::CONTROL | Modifiers::ALT)
                || keys.mods.contains(Modifiers::SUPER | Modifiers::SHIFT)
        }
    };
    free.then_some(keys)
}

/// The keys that start and stop a recording. None while the setting is empty.
fn recording_keys(settings: &Settings) -> Result<Option<Shortcut>, String> {
    match settings.record_shortcut.as_str() {
        "" => Ok(None),
        keys => key_combination(keys)
            .map(Some)
            .ok_or_else(|| "error.dictation.keys".into()),
    }
}

/// Whether the system gives the app the keys of the setting, which may be none.
pub(crate) fn works(settings: &Settings) -> bool {
    recording_keys(settings) == Ok(registered()[Purpose::Recording as usize])
}

/// Registers the saved keys for recording at startup. The settings screen says if that failed.
pub(crate) fn setup(app: &AppHandle, settings: &Settings) {
    let done = recording_keys(settings).and_then(|keys| replace(app, Purpose::Recording, keys));
    if let Err(e) = done {
        eprintln!("recording shortcut not registered: {e}");
    }
}

/// Applies the keys for recording. On an error the old ones keep working.
pub(crate) fn change(app: &AppHandle, old: &Settings, new: &Settings) -> Result<(), String> {
    if old.record_shortcut == new.record_shortcut {
        // They may be free again since the start. Other settings are saved here too, so this must
        // not fail.
        if !works(new) {
            let _ = recording_keys(new).and_then(|keys| replace(app, Purpose::Recording, keys));
        }
        return Ok(());
    }
    let keys = recording_keys(new)?;
    replace(app, Purpose::Recording, keys).inspect_err(|_| setup(app, old))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_that_type_or_belong_to_other_apps_are_refused() {
        for keys in ["Control+Alt+KeyR", "Shift+Super+Digit2", "F6"] {
            assert!(key_combination(keys).is_some(), "{keys}");
        }
        for keys in ["", "KeyD", "Shift+KeyD", "Super+KeyV", "MetaLeft"] {
            assert!(key_combination(keys).is_none(), "{keys}");
        }
        for keys in ["Control+KeyC", "Alt+Space", "Alt+F4"] {
            assert_eq!(key_combination(keys).is_none(), cfg!(windows), "{keys}");
        }
    }

    /// The settings screen gets the keys in the notation that it saves.
    #[test]
    fn keys_are_written_as_the_settings_write_them() {
        for keys in [
            "Control+Alt+KeyR",
            "Alt+Shift+Digit2",
            "Shift+Super+Space",
            "F6",
        ] {
            assert_eq!(notation(&key_combination(keys).unwrap()), keys);
        }
    }

    /// The names in the settings screen have to parse, and no keys at all are fine.
    #[test]
    fn recording_keys_follow_the_setting() {
        let with = |keys: &str| {
            recording_keys(&Settings {
                record_shortcut: keys.into(),
                ..Settings::default()
            })
        };
        assert_eq!(with(""), Ok(None));
        for keys in ["Control+Alt+KeyR", "Control+Shift+KeyR", "Alt+Shift+KeyR"] {
            assert_eq!(with(keys), Ok(key_combination(keys)), "{keys}");
            assert!(with(keys).unwrap().is_some(), "{keys}");
        }
        assert_eq!(with("KeyR"), Err("error.dictation.keys".into()));
    }
}
