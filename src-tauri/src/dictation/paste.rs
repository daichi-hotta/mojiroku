//! Put text at the cursor of the app in front: clipboard, ⌘V, clipboard back (ADR-0065).

use std::ffi::{c_char, c_void, CStr};
use std::sync::{mpsc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSPasteboardTypeString,
    NSPasteboardWriting, NSRunningApplication, NSWorkspace,
};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSNumber, NSOperatingSystemVersion, NSProcessInfo, NSString,
};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use super::away::is_locked;
use super::layout::paste_key;
use super::password::is_password_field;

/// The app in front reads the clipboard after it gets ⌘V. Nothing tells us when it is done.
const READ_TIME: Duration = Duration::from_millis(500);
/// Clipboard managers skip contents with this type (nspasteboard.org).
const TRANSIENT: &str = "org.nspasteboard.TransientType";
/// Password managers mark a password with this and clear it later if nobody else wrote since then.
const CONCEALED: &str = "org.nspasteboard.ConcealedType";

/// The list of the apps that may control other apps. macOS 27.3 calls it "System & App Protection
/// Override", older versions call it "Accessibility".
const ACCESS_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    /// Takes a CFDictionary, which is toll-free bridged with NSDictionary.
    fn AXIsProcessTrustedWithOptions(options: *const NSDictionary<NSString, AnyObject>) -> bool;
}

extern "C" {
    fn dlsym(library: *mut c_void, name: *const c_char) -> *const c_void;
}

/// Whether macOS shows no dialog for the permission. Since 27.3 the user adds mojiroku to the list
/// by hand.
pub(super) fn allowed_by_hand() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 27,
        minorVersion: 3,
        patchVersion: 0,
    })
}

/// Whether macOS lets mojiroku send ⌘V to every other app.
pub(super) fn allowed() -> bool {
    check_access(false)
}

/// Shows the macOS dialog that leads to the list. Since 27.3 there is no dialog, but the list then
/// offers mojiroku under "Recently Requested".
pub(super) fn ask_for_access() {
    check_access(true);
}

/// Opens the list in System Settings, where macOS shows no dialog that leads there.
pub(super) fn open_access_settings(app: &AppHandle) {
    if let Err(e) = app.opener().open_url(ACCESS_SETTINGS, None::<&str>) {
        eprintln!("dictation settings: {e}");
    }
}

fn check_access(ask: bool) -> bool {
    // The value of kAXTrustedCheckOptionPrompt.
    let prompt = NSString::from_str("AXTrustedCheckOptionPrompt");
    let ask = NSNumber::new_bool(ask);
    let mut keys = vec![&*prompt];
    let mut values: Vec<&AnyObject> = vec![&ask];
    // Since 27.3 the user can limit the permission to some apps. The check without a target is true
    // even then, but macOS drops the ⌘V without an error.
    if let (Some(target), Some(all)) = (
        constant(c"kAXTrustedCheckOptionTargetBundleIdentifier"),
        constant(c"kAXTrustedCheckTargetAllApplications"),
    ) {
        keys.push(target);
        values.push(all);
    }
    let options = NSDictionary::from_slices(&keys, &values);
    // SAFETY: `options` is a valid dictionary that outlives the call.
    unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&options)) }
}

/// A CFString constant of a framework, or `None` on a macOS that does not have it yet. Linked the
/// usual way, a missing constant would stop mojiroku at the start.
fn constant(name: &CStr) -> Option<&'static NSString> {
    /// Every library that is loaded.
    const RTLD_DEFAULT: *mut c_void = -2_isize as *mut c_void;
    // SAFETY: `name` ends with a NUL. The symbol is the address of a constant CFStringRef, which is
    // toll-free bridged with NSString and never released.
    unsafe {
        dlsym(RTLD_DEFAULT, name.as_ptr())
            .cast::<Option<&'static NSString>>()
            .as_ref()
            .copied()
            .flatten()
    }
}

/// The process ID of the app in front.
pub(super) fn app_in_front(app: &AppHandle) -> Option<i32> {
    on_main_thread(app, front_pid).flatten()
}

/// The name of an app as the user knows it.
pub(super) fn app_name(pid: i32) -> Option<String> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    Some(app.localizedName()?.to_string())
}

fn front_pid() -> Option<i32> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(front.processIdentifier())
}

/// Puts the clipboard back after the last text.
static CLEANUP: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// What became of a text.
pub(super) struct Pasted {
    /// Otherwise it is on the clipboard.
    pub is_typed: bool,
    /// Whether the user was in a password field at that moment. Also `true` if nobody knows, because
    /// the app is quitting.
    pub in_password_field: bool,
}

/// Pastes `text` if `target` is still in front. The old clipboard comes back a moment later. Otherwise
/// leaves `text` on the clipboard.
pub(super) fn paste(app: &AppHandle, text: String, target: Option<i32>) -> Pasted {
    let mut cleanup = CLEANUP.lock().unwrap_or_else(PoisonError::into_inner);
    // Or this one would take the last text for the clipboard of the user.
    if let Some(last) = cleanup.take() {
        let _ = last.join();
    }
    let pasted = on_main_thread(app, move || {
        // Behind the lock screen the app may still count as in front.
        let same_app = target.is_some() && front_pid() == target && !is_locked();
        let old = same_app.then(read_clipboard);
        let change = write_text(&text, same_app);
        // Only now: the wait for the last clipboard is long enough to get into another field.
        let in_password_field = is_password_field();
        if same_app && press_command_v() {
            return (Some((old, change)), in_password_field);
        }
        if same_app {
            // No ⌘V was sent. Offer the text as an ordinary copy.
            write_text(&text, false);
        }
        (None, in_password_field)
    });
    let (typed, in_password_field) = pasted.unwrap_or((None, true));
    let Some((old, change)) = typed else {
        return Pasted {
            is_typed: false,
            in_password_field,
        };
    };
    let app = app.clone();
    *cleanup = Some(std::thread::spawn(move || {
        std::thread::sleep(READ_TIME);
        on_main_thread(&app, move || {
            // Leave it alone if something was copied in the meantime.
            if NSPasteboard::generalPasteboard().changeCount() == change {
                let mut old = old.unwrap_or_default();
                // Put back, a password would stay there for good.
                if old.iter().flatten().any(|(kind, _)| kind == CONCEALED) {
                    old.clear();
                }
                write_clipboard(&old);
            }
        });
    }));
    Pasted {
        is_typed: true,
        in_password_field,
    }
}

/// AppKit wants the main thread. Waits as long as it takes, because work that was given up would
/// still paste later. `None` if the app is quitting.
fn on_main_thread<T: Send + 'static>(
    app: &AppHandle,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (done, result) = mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = done.send(work());
    })
    .ok()?;
    result.recv().ok()
}

/// Every item on the clipboard with all its forms, such as plain and styled text.
type Clipboard = Vec<Vec<(String, Vec<u8>)>>;

fn read_clipboard() -> Clipboard {
    let Some(items) = NSPasteboard::generalPasteboard().pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            item.types()
                .iter()
                .filter_map(|kind| Some((kind.to_string(), item.dataForType(&kind)?.to_vec())))
                .collect()
        })
        .collect()
}

fn write_clipboard(items: &Clipboard) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = items
        .iter()
        .map(|forms| {
            let item = NSPasteboardItem::new();
            for (kind, data) in forms {
                item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
            }
            ProtocolObject::from_retained(item)
        })
        .collect();
    if !items.is_empty() {
        board.writeObjects(&NSArray::from_retained_slice(&items));
    }
}

/// Returns the clipboard's change count after writing. The text stays on this Mac: without the
/// option, Universal Clipboard offers it to the user's other devices.
fn write_text(text: &str, transient: bool) -> isize {
    let board = NSPasteboard::generalPasteboard();
    board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    // SAFETY: a constant string exported by AppKit.
    let plain = unsafe { NSPasteboardTypeString };
    board.setString_forType(&NSString::from_str(text), plain);
    if transient {
        board.setString_forType(&NSString::from_str(""), &NSString::from_str(TRANSIENT));
    }
    board.changeCount()
}

/// Only on the main thread.
fn press_command_v() -> bool {
    // A private source, so keys the user still holds from the shortcut do not mix in.
    let source = CGEventSource::new(CGEventSourceStateID::Private);
    let key = paste_key();
    for down in [true, false] {
        let Some(event) = CGEvent::new_keyboard_event(source.as_deref(), key, down) else {
            return false;
        };
        CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    true
}
