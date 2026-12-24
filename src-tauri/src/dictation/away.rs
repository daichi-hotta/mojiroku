//! Whether the user is still at the Mac. A recording that goes on without a key must not outlive that.

use std::time::{Duration, Instant, SystemTime};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_graphics::CGSessionCopyCurrentDictionary;
use objc2_foundation::{
    NSActivityOptions, NSDictionary, NSNumber, NSObjectProtocol, NSProcessInfo, NSString,
};

/// The clock of the system may be set while the user speaks, but hardly by more than this.
const ASLEEP: Duration = Duration::from_secs(5);

/// Whether the screen is locked. macOS has no public name for this entry, but has kept it for many
/// versions. Without the entry the answer is no.
pub(super) fn is_locked() -> bool {
    let Some(session) = CGSessionCopyCurrentDictionary() else {
        return false;
    };
    // SAFETY: a CFDictionary is toll-free bridged with NSDictionary, and its keys are strings.
    let session = unsafe {
        &*std::ptr::from_ref(&*session).cast::<NSDictionary<NSString, objc2::runtime::AnyObject>>()
    };
    session
        .objectForKey(&NSString::from_str("CGSSessionScreenIsLocked"))
        .and_then(|locked| locked.downcast::<NSNumber>().ok())
        .is_some_and(|locked| locked.boolValue())
}

/// Says when the screen was locked or the Mac slept.
pub(super) struct Presence {
    /// Stands still while the Mac sleeps.
    awake: Instant,
    always: SystemTime,
}

impl Presence {
    pub(super) fn new() -> Self {
        Self {
            awake: Instant::now(),
            always: SystemTime::now(),
        }
    }

    pub(super) fn is_away(&self) -> bool {
        let passed = self.always.elapsed().unwrap_or_default();
        passed > self.awake.elapsed() + ASLEEP || is_locked()
    }
}

/// Keeps the screen on until it is dropped.
pub(super) struct Awake(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Awake {
    pub(super) fn new() -> Self {
        Self(
            NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                NSActivityOptions::IdleDisplaySleepDisabled | NSActivityOptions::UserInitiated,
                &NSString::from_str("Dictation"),
            ),
        )
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: macOS gave this activity in `new`, and it ends only once.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
