//! Menu bar support (ADR-0026).
//!
//! Keep mojiroku running in the background for meeting prompts.
//!
//! macOS notifications lack action buttons. Confirm recording inside the app.

use std::sync::Mutex;

use mojiroku_core::lang::Lang;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, Runtime,
};
use tauri_plugin_notification::{NotificationExt, PermissionState};

/// Restore and focus the main window even when minimized or hidden.
pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

/// Request macOS notification access if undecided. Failure is nonfatal.
fn ensure_notification_permission<R: Runtime>(app: &AppHandle<R>) {
    match app.notification().permission_state() {
        Ok(PermissionState::Granted) => {}
        Ok(_) => {
            let _ = app.notification().request_permission();
        }
        Err(_) => {}
    }
}

const TRAY_ID: &str = "main-tray";

/// What the menu shows. The app reports each change of the recording (Issue #630).
#[derive(Clone, Copy)]
struct Shown {
    lang: Lang,
    /// The first entry stops the running recording instead of starting one.
    recording: bool,
    /// The second entry resumes the recording instead of pausing it.
    paused: bool,
    /// Off while a recording starts or is saved.
    enabled: bool,
}

/// `enabled` is off until the app can answer a click.
static SHOWN: Mutex<Shown> = Mutex::new(Shown {
    lang: Lang::En,
    recording: false,
    paused: false,
    enabled: false,
});

/// The texts of the entries that record, show the window and quit the app.
fn labels(lang: Lang, recording: bool) -> [&'static str; 3] {
    match (lang, recording) {
        (Lang::Ja, false) => ["会議を録音", "mojiroku を表示", "終了"],
        (Lang::Ja, true) => ["録音を停止して保存", "mojiroku を表示", "終了"],
        (Lang::En, false) => ["Record a meeting", "Show mojiroku", "Quit"],
        (Lang::En, true) => ["Stop and save the recording", "Show mojiroku", "Quit"],
    }
}

/// The text of the entry that pauses and resumes the running recording (ADR-0091).
fn pause_label(lang: Lang, paused: bool) -> &'static str {
    match (lang, paused) {
        (Lang::Ja, false) => "録音を一時停止",
        (Lang::Ja, true) => "録音を再開",
        (Lang::En, false) => "Pause the recording",
        (Lang::En, true) => "Resume the recording",
    }
}

fn menu<R: Runtime>(app: &AppHandle<R>, shown: Shown) -> tauri::Result<Menu<R>> {
    let [record, show, quit] = labels(shown.lang, shown.recording);
    // The id says what the entry offered, so a late click never does the opposite.
    let id = if shown.recording { "stop" } else { "record" };
    let record_i = MenuItem::with_id(app, id, record, shown.enabled, None::<&str>)?;
    let show_i = MenuItem::with_id(app, "show", show, true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&record_i, &show_i, &quit_i])?;
    if shown.recording {
        let id = if shown.paused { "resume" } else { "pause" };
        let label = pause_label(shown.lang, shown.paused);
        let pause_i = MenuItem::with_id(app, id, label, shown.enabled, None::<&str>)?;
        menu.insert(&pause_i, 1)?;
    }
    Ok(menu)
}

/// Change what the menu shows. On a failure the old menu stays.
fn update<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut Shown)) {
    let shown = {
        let mut shown = SHOWN.lock().unwrap();
        change(&mut shown);
        *shown
    };
    let changed = menu(app, shown).and_then(|menu| match app.tray_by_id(TRAY_ID) {
        Some(tray) => tray.set_menu(Some(menu)),
        None => Ok(()),
    });
    if let Err(e) = changed {
        eprintln!("[tray] the menu stays as it was: {e}");
    }
}

/// Show the menu in another language after a change in the settings.
pub fn set_language<R: Runtime>(app: &AppHandle<R>, lang: Lang) {
    update(app, |shown| shown.lang = lang);
}

/// Offer to start, or to stop and pause a recording, as the app reports it.
#[tauri::command]
pub(crate) fn set_tray_recording(app: AppHandle, recording: bool, paused: bool, enabled: bool) {
    update(&app, |shown| {
        shown.recording = recording;
        shown.paused = paused;
        shown.enabled = enabled;
    });
}

/// The app starts and stops recordings, so it gets the click, with the window in front: it shows a
/// missing permission, the live captions, and the saved recording.
fn record<R: Runtime>(app: &AppHandle<R>, start: bool) {
    show_main(app);
    let _ = app.emit("tray://record", start);
}

/// The window stays where it is: the user is in a meeting, and the menu shows the new state.
fn pause<R: Runtime>(app: &AppHandle<R>, paused: bool) {
    let _ = app.emit("tray://pause", paused);
}

/// The keys for recording (`shortcuts.rs`) do what the first entry offers.
#[cfg(target_os = "macos")]
pub(crate) fn toggle_recording<R: Runtime>(app: &AppHandle<R>) {
    let shown = *SHOWN.lock().unwrap();
    if shown.enabled {
        record(app, !shown.recording);
    }
}

/// Create the tray once during setup.
pub fn setup_tray<R: Runtime>(app: &AppHandle<R>, lang: Lang) -> tauri::Result<()> {
    ensure_notification_permission(app);

    let shown = {
        let mut shown = SHOWN.lock().unwrap();
        shown.lang = lang;
        *shown
    };
    let menu = menu(app, shown)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("mojiroku")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "record" => record(app, true),
            "stop" => record(app, false),
            "pause" => pause(app, true),
            "resume" => pause(app, false),
            "show" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        });

    // Use a monochrome template image for the macOS menu bar.
    #[cfg(target_os = "macos")]
    {
        builder = builder.icon_templated(tauri::include_image!("icons/tray-template.png"));
    }
    // Reuse the default window icon on other platforms when available.
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_has_texts_in_both_languages() {
        assert_eq!(
            labels(Lang::Ja, false),
            ["会議を録音", "mojiroku を表示", "終了"]
        );
        assert_eq!(
            labels(Lang::En, false),
            ["Record a meeting", "Show mojiroku", "Quit"]
        );
        // Only the first entry follows the recording.
        for (lang, stop) in [
            (Lang::Ja, "録音を停止して保存"),
            (Lang::En, "Stop and save the recording"),
        ] {
            assert_eq!(labels(lang, true)[0], stop);
            assert_eq!(labels(lang, true)[1..], labels(lang, false)[1..]);
        }
        assert_eq!(pause_label(Lang::Ja, false), "録音を一時停止");
        assert_eq!(pause_label(Lang::En, true), "Resume the recording");
    }
}
