//! Which key to press for ⌘V. An event names a key by its place on the keyboard, and the layout decides
//! what it types: V is where QWERTY has it, and elsewhere on Dvorak.
//!
//! `tests/keyboard_layouts.rs` tries this with the layouts of macOS. It needs the main thread, which
//! an ordinary test does not get.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSData, NSString};

/// The place of V on QWERTY.
const QWERTY_V: u16 = 9;
/// Places on a keyboard.
const KEYS: std::ops::Range<u16> = 0..128;

/// From Carbon's `Events.h` and `UnicodeUtilities.h`.
const COMMAND_HELD: u32 = 1;
const KEY_DOWN: u16 = 0;
const NO_DEAD_KEYS: u32 = 1;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static NSString;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut AnyObject;
    fn TISGetInputSourceProperty(source: &AnyObject, key: &NSString) -> *const AnyObject;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        room: usize,
        length: *mut usize,
        typed: *mut u16,
    ) -> i32;
}

/// The key that means V with ⌘ now, or the one of QWERTY. With an input method, such as the one for
/// Japanese, the layout below it counts. Only on the main thread.
pub(super) fn paste_key() -> u16 {
    // SAFETY: the caller of a "Copy" function owns the result.
    let source = unsafe { Retained::from_raw(TISCopyCurrentKeyboardLayoutInputSource()) };
    source
        .and_then(|source| key_for_v(&source))
        .unwrap_or(QWERTY_V)
}

/// The key that types "v" while ⌘ is held. Some layouts change with ⌘, such as "Dvorak - QWERTY ⌘".
pub(super) fn key_for_v(source: &AnyObject) -> Option<u16> {
    // SAFETY: the property is a CFData, which is toll-free bridged with NSData, or null. The source
    // keeps it alive.
    let layout = unsafe {
        TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
            .cast::<NSData>()
            .as_ref()?
    }
    .to_vec();
    // The place on QWERTY first, in case that two keys type it.
    std::iter::once(QWERTY_V)
        .chain(KEYS)
        .find(|&key| typed_with_command(&layout, key) == Some(u16::from(b'v')))
}

fn typed_with_command(layout: &[u8], key: u16) -> Option<u16> {
    let mut typed = [0_u16; 4];
    let (mut length, mut dead_keys) = (0, 0);
    // SAFETY: `layout` is a whole keyboard layout from macOS, and `typed` has the room that is named.
    let status = unsafe {
        UCKeyTranslate(
            layout.as_ptr(),
            key,
            KEY_DOWN,
            COMMAND_HELD,
            u32::from(LMGetKbdType()),
            NO_DEAD_KEYS,
            &mut dead_keys,
            typed.len(),
            &mut length,
            typed.as_mut_ptr(),
        )
    };
    (status == 0 && length == 1).then_some(typed[0])
}
