//! Whether the user types a password now.

use super::away;

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// As far as macOS knows. The password that unlocks the Mac does not count: nothing is dictated there.
pub(super) fn is_password_field() -> bool {
    // SAFETY: takes nothing and only reads.
    unsafe { IsSecureEventInputEnabled() != 0 && !away::is_locked() }
}
