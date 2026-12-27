//! ⌘V on the keyboard layouts that macOS ships. Has no test harness, because macOS answers questions
//! about layouts only on the main thread.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSString};

#[path = "../../src/dictation/layout.rs"]
mod layout;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyInputSourceID: &'static NSString;
    fn TISCreateInputSourceList(
        properties: &NSDictionary<NSString, NSString>,
        all_installed: bool,
    ) -> *mut NSArray<AnyObject>;
}

/// A layout of macOS, also if the user has not added it.
fn installed(name: &str) -> Retained<AnyObject> {
    let id = NSString::from_str(&format!("com.apple.keylayout.{name}"));
    // SAFETY: the caller of a "Create" function owns the result, an array of input sources.
    let sources = unsafe {
        let properties = NSDictionary::from_slices(&[kTISPropertyInputSourceID], &[&*id]);
        Retained::from_raw(TISCreateInputSourceList(&properties, true))
    };
    sources
        .and_then(|sources| sources.firstObject())
        .unwrap_or_else(|| panic!("macOS has no layout {name}"))
}

pub(super) fn main() {
    for (name, key) in [
        ("US", 9),
        // Where QWERTY has the period.
        ("Dvorak", 47),
        // Dvorak, but QWERTY while ⌘ is held.
        ("DVORAK-QWERTYCMD", 9),
        // Types no Latin letters without ⌘.
        ("Russian", 9),
    ] {
        assert_eq!(layout::key_for_v(&installed(name)), Some(key), "{name}");
        println!("{name}: {key}");
    }
    println!("now: {}", layout::paste_key());
}
