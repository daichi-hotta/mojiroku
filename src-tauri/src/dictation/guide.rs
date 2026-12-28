//! The small window beside System Settings that shows how to allow mojiroku (ADR-0065).
//!
//! macOS tells other apps neither which list is open nor what the user clicked. So the window shows all
//! steps again and again. It stays beside System Settings, and closes once macOS allows mojiroku.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use mojiroku_core::lang::Lang;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
    NSRunningApplication, NSWindow, NSWindowButton,
};
use objc2_core_graphics::{kCGNullWindowID, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{
    ns_string, NSArray, NSBundle, NSDictionary, NSFileManager, NSNumber, NSString, NSUserDefaults,
};
use tauri::{
    AppHandle, LogicalPosition, Manager, TitleBarStyle, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use super::{display_language, load_settings, paste, register};

const LABEL: &str = "access-guide";
/// `AccessWindow.tsx` is made for this size.
const WIDTH: f64 = 316.0;
const HEIGHT: f64 = 388.0;
/// To System Settings, and to the edge of the screen.
const GAP: f64 = 12.0;
/// How far its top is below that of System Settings.
const LOWER: f64 = 96.0;
/// Where the "OK" buttons end in System Settings, from its left edge. They are the ones farthest right.
const LAST_BUTTON: f64 = 620.0;
/// How often to look where System Settings is and what macOS allows.
const LOOK_AROUND: Duration = Duration::from_millis(200);
/// System Settings needs a moment to quit and to open.
const TIME_TO_OPEN: Duration = Duration::from_secs(15);
/// After this time the list opens in the System Settings that still runs.
const TIME_TO_QUIT: Duration = Duration::from_secs(3);

/// When the user last asked for the list. A guide that is already there then waits anew.
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// In points from the top left of the main screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// What the drawn System Settings shows.
#[derive(serde::Serialize)]
pub(crate) struct AccessGuide {
    app_name: String,
    /// System Settings has the language of macOS, also if mojiroku has another one.
    mac_language: &'static str,
}

#[tauri::command]
pub(crate) fn access_guide() -> AccessGuide {
    // With ".app" if the user's Finder shows that, as in System Settings.
    let path = NSBundle::mainBundle().bundlePath();
    let app_name = NSFileManager::defaultManager().displayNameAtPath(&path);
    AccessGuide {
        app_name: app_name.to_string(),
        mac_language: match mac_is_japanese() {
            true => "ja",
            false => "en",
        },
    }
}

#[tauri::command]
pub(crate) fn close_access_guide(app: AppHandle) {
    close(&app);
}

pub(super) fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.close();
    }
}

/// A click in the window brings mojiroku to the front. This gives System Settings the keyboard back.
#[tauri::command]
pub(crate) fn return_to_system_settings() {
    // A command that is not async runs on the main thread.
    if let (Some(main), Some(settings)) = (MainThreadMarker::new(), system_settings()) {
        NSApplication::sharedApplication(main).yieldActivationToApplication(&settings);
        settings.activateFromApplication_options(
            &NSRunningApplication::currentApplication(),
            NSApplicationActivationOptions::empty(),
        );
    }
}

fn mac_is_japanese() -> bool {
    // Not the languages of this app, which the user can choose for each app.
    let global = NSUserDefaults::standardUserDefaults()
        .persistentDomainForName(ns_string!("NSGlobalDomain"));
    global
        .and_then(|settings| settings.objectForKey(ns_string!("AppleLanguages")))
        .and_then(|languages| languages.downcast::<NSArray>().ok())
        .and_then(|languages| languages.firstObject())
        .and_then(|first| first.downcast::<NSString>().ok())
        .is_some_and(|first| first.to_string().starts_with("ja"))
}

/// Opens the list in a new System Settings, and shows the window as soon as that is there.
pub(super) fn open(app: &AppHandle) {
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    let app = app.clone();
    std::thread::spawn(move || {
        quit_system_settings();
        paste::open_access_settings(&app);
        if app.get_webview_window(LABEL).is_some() {
            return;
        }
        if let Err(e) = guide(&app) {
            eprintln!("access guide: {e}");
        }
    });
}

fn is_too_late() -> bool {
    let asked = *ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    asked.is_none_or(|asked| asked.elapsed() > TIME_TO_OPEN)
}

fn guide(app: &AppHandle) -> tauri::Result<()> {
    let title = match display_language(app) {
        Lang::Ja => "mojiroku を許可する",
        Lang::En => "Allow mojiroku",
    };
    let page = WebviewUrl::App("index.html#access-guide".into());
    let window = WebviewWindowBuilder::new(app, LABEL, page)
        .title(title)
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .always_on_top(true)
        // The first click counts, although System Settings has the keyboard.
        .accept_first_mouse(true)
        .title_bar_style(TitleBarStyle::Overlay)
        .hidden_title(true)
        .visible(false)
        .focused(false)
        .focusable(false)
        .build()?;
    on_window(&window, |window| {
        // The page has its own button to close it.
        for button in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(button) = window.standardWindowButton(button) {
                button.setHidden(true);
            }
        }
    })?;

    let mut place = None;
    // Until the user closes it.
    while app.get_webview_window(LABEL).is_some() {
        if paste::allowed() {
            window.close()?;
            // The key has to work at once. Alone, its watcher looks for the permission once a second.
            if let Ok(settings) = load_settings(app) {
                let _ = register(app, &settings);
            }
            // Where the user can try it now.
            crate::tray::show_main(app);
            return Ok(());
        }
        let (is_open, settings) = autoreleasepool(|_| match system_settings() {
            Some(settings) => (true, window_in_front(settings.processIdentifier())),
            None => (false, None),
        });
        if !is_open && is_too_late() {
            return window.close();
        }
        let new = match settings {
            Some(settings) => screen_of(&window, settings)?.map(|screen| beside(settings, screen)),
            None => None,
        };
        if new != place {
            place = new;
            if let Some((x, y)) = new {
                window.set_position(LogicalPosition::new(x, y))?;
            }
            on_window(&window, move |window| match new {
                // The keyboard stays with System Settings.
                Some(_) => window.orderFrontRegardless(),
                None => window.orderOut(None),
            })?;
        }
        std::thread::sleep(LOOK_AROUND);
    }
    Ok(())
}

fn on_window(
    window: &WebviewWindow,
    then: impl FnOnce(&NSWindow) + Send + 'static,
) -> tauri::Result<()> {
    let of_tauri = window.clone();
    window.run_on_main_thread(move || {
        if let Ok(window) = of_tauri.ns_window() {
            // SAFETY: this is the main thread, and Tauri keeps the window while `of_tauri` exists.
            then(unsafe { &*window.cast::<NSWindow>() });
        }
    })
}

fn system_settings() -> Option<Retained<NSRunningApplication>> {
    let name = ns_string!("com.apple.systempreferences");
    NSRunningApplication::runningApplicationsWithBundleIdentifier(name).firstObject()
}

/// Quits System Settings as ⌘Q does, and waits for its end.
///
/// Until it quits, System Settings keeps the bundle ID that it once read for the path of an app. If it is
/// open since before the update that changed the ID (ADR-0079), it saves a permission under the old ID, and
/// mojiroku never gets it.
///
/// `false` if it still runs, for example because it asks for a password.
pub(crate) fn quit_system_settings() -> bool {
    let pid = autoreleasepool(|_| {
        let settings = system_settings()?;
        settings.terminate();
        Some(settings.processIdentifier())
    });
    let Some(pid) = pid.filter(|pid| *pid > 0) else {
        return true;
    };
    let asked = Instant::now();
    // SAFETY: signal 0 is not sent, it only asks whether the process exists.
    while unsafe { libc::kill(pid, 0) } == 0 {
        if asked.elapsed() > TIME_TO_QUIT {
            eprintln!("System Settings did not quit");
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// The largest window of System Settings on the screen, or `None` while another app is in front of it.
/// That can be mojiroku too, but not the guide, which has a layer of its own.
fn window_in_front(pid: i32) -> Option<Area> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID)?;
    // SAFETY: CFArray and its CFDictionaries are toll-free bridged, and `list` outlives this.
    let list: &NSArray<NSDictionary<NSString, AnyObject>> = unsafe { &*(&raw const *list).cast() };
    let own = std::process::id() as f64;
    let mut largest: Option<Area> = None;
    // From the front to the back.
    for window in list {
        // The menu bar, the Dock and the like are in other layers.
        if number(&window, "kCGWindowLayer") != Some(0.0) {
            continue;
        }
        let owner = number(&window, "kCGWindowOwnerPID")?;
        if owner == f64::from(pid) {
            let area = area(&window)?;
            if largest.is_none_or(|l| area.width * area.height > l.width * l.height) {
                largest = Some(area);
            }
        } else if largest.is_none() && (owner == own || is_app(owner as i32)) {
            return None;
        }
    }
    largest
}

/// Not a helper of macOS, such as the one that asks for the password.
fn is_app(pid: i32) -> bool {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .is_some_and(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
}

/// The constants with the names of the keys have the same text as their names.
fn number(values: &NSDictionary<NSString, AnyObject>, key: &str) -> Option<f64> {
    let value = values.objectForKey(&NSString::from_str(key))?;
    Some(value.downcast::<NSNumber>().ok()?.as_f64())
}

fn area(window: &NSDictionary<NSString, AnyObject>) -> Option<Area> {
    let bounds = window.objectForKey(ns_string!("kCGWindowBounds"))?;
    let bounds = bounds.downcast::<NSDictionary>().ok()?;
    // SAFETY: the bounds have the keys of CGRectCreateDictionaryRepresentation.
    let bounds = unsafe { bounds.cast_unchecked::<NSString, AnyObject>() };
    Some(Area {
        x: number(bounds, "X")?,
        y: number(bounds, "Y")?,
        width: number(bounds, "Width")?,
        height: number(bounds, "Height")?,
    })
}

/// The screen that shows most of a window, without the menu bar and the Dock.
fn screen_of(window: &WebviewWindow, area: Area) -> tauri::Result<Option<Area>> {
    let screens = window.available_monitors()?;
    let screens = screens.iter().map(|screen| {
        let (scale, free) = (screen.scale_factor(), screen.work_area());
        let (corner, size) = (
            free.position.to_logical::<f64>(scale),
            free.size.to_logical::<f64>(scale),
        );
        Area {
            x: corner.x,
            y: corner.y,
            width: size.width,
            height: size.height,
        }
    });
    Ok(screens
        .filter(|screen| shared(*screen, area) > 0.0)
        .max_by(|a, b| shared(*a, area).total_cmp(&shared(*b, area))))
}

/// How much two areas have in common, in square points.
fn shared(a: Area, b: Area) -> f64 {
    let width = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let height = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    width.max(0.0) * height.max(0.0)
}

/// The top left corner of the guide: to the right of System Settings, or to the left. Without room on
/// either side it covers a part of System Settings where no step has its button: the right edge, or
/// the list on the left. There it is higher, because the buttons of two steps are at the bottom left.
fn beside(settings: Area, screen: Area) -> (f64, f64) {
    let last = screen.x + screen.width - GAP - WIDTH;
    let right = settings.x + settings.width + GAP;
    let left = settings.x - GAP - WIDTH;
    let first = screen.x + GAP;
    let (x, lower) = match () {
        _ if right <= last => (right, LOWER),
        _ if left >= first => (left, LOWER),
        _ if settings.x + LAST_BUTTON <= last => (last, LOWER),
        _ => (first, 0.0),
    };
    let lowest = screen.y + screen.height - GAP - HEIGHT;
    (x, (settings.y + lower).min(lowest).max(screen.y + GAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area {
        x: 0.0,
        y: 33.0,
        width: 1512.0,
        height: 860.0,
    };

    fn settings(x: f64, y: f64) -> Area {
        Area {
            x,
            y,
            width: 738.0,
            height: 625.0,
        }
    }

    #[test]
    fn the_guide_is_beside_system_settings_and_on_the_screen() {
        assert_eq!(beside(settings(200.0, 100.0), SCREEN), (950.0, 196.0));
        // No room on the right.
        assert_eq!(beside(settings(700.0, 100.0), SCREEN), (372.0, 196.0));
        // The lower end of the screen.
        assert_eq!(beside(settings(200.0, 500.0), SCREEN), (950.0, 493.0));
        // A small screen has no room on either side: the right edge, or the list on the left.
        let small = Area {
            width: 1024.0,
            ..SCREEN
        };
        assert_eq!(beside(settings(60.0, 100.0), small), (696.0, 196.0));
        assert_eq!(beside(settings(150.0, 100.0), small), (12.0, 100.0));
        // The screen on the left of the main one.
        let left = Area {
            x: -1920.0,
            ..SCREEN
        };
        assert_eq!(beside(settings(-1900.0, 100.0), left), (-1150.0, 196.0));
    }

    #[test]
    fn a_screen_is_found_by_the_part_of_the_window_it_shows() {
        // The middle of System Settings is below the screen.
        assert_eq!(shared(SCREEN, settings(200.0, 700.0)), 738.0 * 193.0);
        assert_eq!(shared(SCREEN, settings(1600.0, 100.0)), 0.0);
    }
}
