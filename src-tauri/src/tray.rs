//! Menu bar support (ADR-0026).
//!
//! Keep mojiroku running in the background for meeting prompts.
//!
//! macOS notifications lack action buttons. Confirm recording inside the app.

use mojiroku_core::lang::Lang;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, Runtime,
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

/// The texts of the entries that show the window and quit the app.
fn labels(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::Ja => ("mojiroku を表示", "終了"),
        Lang::En => ("Show mojiroku", "Quit"),
    }
}

fn menu<R: Runtime>(app: &AppHandle<R>, lang: Lang) -> tauri::Result<Menu<R>> {
    let (show, quit) = labels(lang);
    let show_i = MenuItem::with_id(app, "show", show, true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    Menu::with_items(app, &[&show_i, &quit_i])
}

/// Show the menu in another language after a change in the settings. On a failure the old one stays.
pub fn set_language<R: Runtime>(app: &AppHandle<R>, lang: Lang) {
    let changed = menu(app, lang).and_then(|menu| match app.tray_by_id(TRAY_ID) {
        Some(tray) => tray.set_menu(Some(menu)),
        None => Ok(()),
    });
    if let Err(e) = changed {
        eprintln!("[tray] the menu keeps its language: {e}");
    }
}

/// Create the tray once during setup.
pub fn setup_tray<R: Runtime>(app: &AppHandle<R>, lang: Lang) -> tauri::Result<()> {
    ensure_notification_permission(app);

    let menu = menu(app, lang)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("mojiroku")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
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
        assert_eq!(labels(Lang::Ja), ("mojiroku を表示", "終了"));
        assert_eq!(labels(Lang::En), ("Show mojiroku", "Quit"));
    }
}
