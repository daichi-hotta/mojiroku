//! Menu bar support (ADR-0026).
//!
//! Keep mojiroku running in the background for meeting prompts.
//!
//! macOS notifications lack action buttons. Confirm recording inside the app.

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

/// Create the tray once during setup.
pub fn setup_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    ensure_notification_permission(app);

    let show_i = MenuItem::with_id(app, "show", "mojiroku を表示", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "終了", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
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
