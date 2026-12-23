//! Put text at the cursor of the app in front: clipboard, ⌘V, clipboard back (ADR-0065).

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting, NSWorkspace,
};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSNumber, NSOperatingSystemVersion, NSProcessInfo, NSString,
};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use super::Problem;

/// The V key by position. Layouts that move V, such as Dvorak, are not supported yet.
const KEY_V: u16 = 9;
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
/// kAXErrorAPIDisabled: the user did not allow mojiroku to control this app.
const NOT_ALLOWED: i32 = -25211;
/// An app that hangs must not hold up the paste for the usual six seconds.
const ANSWER_SECONDS: f32 = 1.0;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    /// Takes a CFDictionary, which is toll-free bridged with NSDictionary.
    fn AXIsProcessTrustedWithOptions(options: *const NSDictionary<NSString, NSNumber>) -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> *const c_void;
    fn AXUIElementSetMessagingTimeout(element: *const c_void, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: *const c_void,
        attribute: *const NSString,
        value: *mut *const c_void,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: NonNull<c_void>);
}

/// Since macOS 27.3 the user adds mojiroku to the list by hand, and can limit it to some apps.
pub(super) fn chosen_by_hand() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 27,
        minorVersion: 3,
        patchVersion: 0,
    })
}

/// Whether macOS lets mojiroku send ⌘V to other apps, or since 27.3 to at least one.
pub(super) fn allowed() -> bool {
    // SAFETY: no arguments and no preconditions.
    unsafe { AXIsProcessTrusted() }
}

/// Whether macOS lets mojiroku send ⌘V to this app. macOS drops the keys without an error if not.
/// For an app that the user set to "Ask First", this question makes macOS ask.
fn allowed_in(pid: i32) -> bool {
    if !chosen_by_hand() {
        return allowed();
    }
    // SAFETY: takes any process ID. The result is owned and released below.
    let Some(app) = NonNull::new(unsafe { AXUIElementCreateApplication(pid) }.cast_mut()) else {
        return true;
    };
    let attribute = NSString::from_str("AXFocusedUIElement");
    let mut value = std::ptr::null();
    // SAFETY: `app` and `attribute` outlive the calls, and NSString is a CFString. `value` is null
    // or an object that we own.
    let answer = unsafe {
        AXUIElementSetMessagingTimeout(app.as_ptr(), ANSWER_SECONDS);
        let answer =
            AXUIElementCopyAttributeValue(app.as_ptr(), Retained::as_ptr(&attribute), &mut value);
        if let Some(value) = NonNull::new(value.cast_mut()) {
            CFRelease(value);
        }
        CFRelease(app);
        answer
    };
    // Other errors only mean that the app has no answer, for example because nothing has focus.
    answer != NOT_ALLOWED
}

/// Opens the list in System Settings if macOS shows no dialog that leads there.
pub(super) fn open_access_settings(app: &AppHandle) {
    if !chosen_by_hand() {
        return;
    }
    if let Err(e) = app.opener().open_url(ACCESS_SETTINGS, None::<&str>) {
        eprintln!("dictation settings: {e}");
    }
}

/// Shows the macOS dialog that leads to the list. Since 27.3 there is no dialog, but the list then
/// offers mojiroku under "Recently Requested".
pub(super) fn ask_for_access() {
    // The value of kAXTrustedCheckOptionPrompt.
    let prompt = NSString::from_str("AXTrustedCheckOptionPrompt");
    let options = NSDictionary::from_slices(&[&*prompt], &[&*NSNumber::new_bool(true)]);
    // SAFETY: `options` is a valid dictionary that outlives the call.
    unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&options)) };
}

/// The process ID of the app in front.
pub(super) fn app_in_front(app: &AppHandle) -> Option<i32> {
    on_main_thread(app, front_pid).flatten()
}

fn front_pid() -> Option<i32> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(front.processIdentifier())
}

/// Pastes `text` if `target` is still in front and puts the old clipboard back. On an error `text`
/// is on the clipboard.
pub(super) fn paste(app: &AppHandle, text: String, target: Option<i32>) -> Result<(), Problem> {
    // Not on the main thread, because the other app has to answer.
    let may_paste = target.is_none_or(allowed_in);
    let pasted = on_main_thread(app, move || {
        let same_app = target.is_some() && front_pid() == target;
        let paste = same_app && may_paste;
        let old = paste.then(read_clipboard);
        let change = write_text(&text, paste);
        if paste && press_command_v() {
            return Ok((old, change));
        }
        if paste {
            // No ⌘V was sent. Offer the text as an ordinary copy.
            write_text(&text, false);
        }
        Err(if same_app && !may_paste {
            Problem::NotAllowedHere
        } else {
            Problem::Copied
        })
    });
    let (old, change) = pasted.unwrap_or(Err(Problem::Copied))?;
    std::thread::sleep(READ_TIME);
    on_main_thread(app, move || {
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
    Ok(())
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

/// Returns the clipboard's change count after writing.
fn write_text(text: &str, transient: bool) -> isize {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: a constant string exported by AppKit.
    let plain = unsafe { NSPasteboardTypeString };
    board.setString_forType(&NSString::from_str(text), plain);
    if transient {
        board.setString_forType(&NSString::from_str(""), &NSString::from_str(TRANSIENT));
    }
    board.changeCount()
}

fn press_command_v() -> bool {
    // A private source, so keys the user still holds from the shortcut do not mix in.
    let source = CGEventSource::new(CGEventSourceStateID::Private);
    for down in [true, false] {
        let Some(event) = CGEvent::new_keyboard_event(source.as_deref(), KEY_V, down) else {
            return false;
        };
        CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    true
}
