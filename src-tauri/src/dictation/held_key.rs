//! One key held alone, such as the right ⌘. The global shortcuts of macOS need a second key, so
//! this follows the modifier keys in all apps. macOS allows that only with the permission that
//! dictation needs for typing anyway. No other key is followed.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask};
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};
use objc2_foundation::NSProcessInfo;
use tauri::AppHandle;

use super::paste;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeldKey {
    RightCommand,
    RightOption,
    Fn,
}

impl HeldKey {
    /// The names of the browser for the keys, which has none for fn.
    pub(super) fn parse(shortcut: &str) -> Option<Self> {
        match shortcut {
            "MetaRight" => Some(Self::RightCommand),
            "AltRight" => Some(Self::RightOption),
            "Fn" => Some(Self::Fn),
            _ => None,
        }
    }

    /// Whether so many shortcuts have it that nothing may appear before it is clear that this is none.
    pub(super) fn is_in_shortcuts(self) -> bool {
        self != Self::Fn
    }

    fn code(self) -> u16 {
        match self {
            Self::RightCommand => 54,
            Self::RightOption => 61,
            Self::Fn => 63,
        }
    }

    /// Its bit in the modifier flags of an event (IOLLEvent.h).
    fn flag(self) -> usize {
        match self {
            Self::RightCommand => 0x10,
            Self::RightOption => 0x40,
            Self::Fn => 0x80_0000,
        }
    }
}

/// Both ⌃, ⇧, ⌘ and ⌥, and fn. Not caps lock.
const ALL_MODIFIERS: usize = 0x80_207F;
/// Another key this soon means a shortcut such as ⌘C. Later it is a slip, and the text that was
/// already spoken must not get lost.
pub(super) const SHORTCUT: Duration = Duration::from_secs(1);

/// Whether a key or the mouse was pressed while the key was down. macOS says only how long ago that
/// was, not which key, and it also counts ⌘Tab and ⌘Space, which it does not pass on to any app.
pub(super) fn used_in_shortcut(down: Instant, up: Instant) -> bool {
    [CGEventType::KeyDown, CGEventType::LeftMouseDown]
        .into_iter()
        .any(|event| {
            let hardware = CGEventSourceStateID::HIDSystemState;
            let secs_ago = CGEventSource::seconds_since_last_event_type(hardware, event);
            // fn may count as a key when it goes up.
            (up.elapsed().as_secs_f64()..down.elapsed().as_secs_f64()).contains(&secs_ago)
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Pressed,
    Released,
    /// Another modifier joined it, as in ⌘⇧4.
    Shortcut,
}

/// A modifier key that went down or up, and the modifiers that are down now.
#[derive(Clone, Copy)]
struct Modifier {
    code: u16,
    flags: usize,
}

struct Watch {
    key: HeldKey,
    /// When the key went down alone.
    since: Option<f64>,
}

impl Watch {
    fn next(&mut self, modifier: Modifier, now: f64) -> Option<Change> {
        let this_key = modifier.code == self.key.code();
        let Some(since) = self.since else {
            let alone = this_key && modifier.flags & ALL_MODIFIERS == self.key.flag();
            self.since = alone.then_some(now);
            return alone.then_some(Change::Pressed);
        };
        if this_key {
            self.since = None;
            return Some(Change::Released);
        }
        if now - since < SHORTCUT.as_secs_f64() {
            self.since = None;
            return Some(Change::Shortcut);
        }
        None
    }
}

/// Goes up with every new choice of keys, so that an older one ends.
static NEWEST: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Only on the main thread.
    static MONITORS: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
}

/// Calls `changed` on the main thread, with the time of the change, as soon as the permission is there.
pub(super) fn watch(
    app: &AppHandle,
    key: HeldKey,
    changed: impl Fn(Change, Instant) + Clone + Send + 'static,
) {
    let turn = NEWEST.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        // macOS sends nothing to a monitor that was made before the permission was given.
        while !paste::allowed() {
            std::thread::sleep(Duration::from_secs(1));
            if NEWEST.load(Ordering::SeqCst) != turn {
                return;
            }
        }
        let _ = app.run_on_main_thread(move || {
            if NEWEST.load(Ordering::SeqCst) == turn {
                remove_monitors();
                add_monitors(key, changed);
            }
        });
    });
}

/// Nobody can take a single key away.
pub(super) fn can_be_followed() -> bool {
    true
}

pub(super) fn stop_watching(app: &AppHandle) {
    NEWEST.fetch_add(1, Ordering::SeqCst);
    let _ = app.run_on_main_thread(remove_monitors);
}

fn add_monitors(key: HeldKey, changed: impl Fn(Change, Instant) + Clone + 'static) {
    let mask = NSEventMask::FlagsChanged;
    let watch = std::rc::Rc::new(RefCell::new(Watch { key, since: None }));
    let follow = move |event: NonNull<NSEvent>| {
        // SAFETY: AppKit passes a valid event.
        let event = unsafe { event.as_ref() };
        let modifier = Modifier {
            code: event.keyCode(),
            flags: event.modifierFlags().0,
        };
        let change = watch.borrow_mut().next(modifier, event.timestamp());
        if let Some(change) = change {
            // The event may have waited for the main thread.
            let secs_ago = NSProcessInfo::processInfo().systemUptime() - event.timestamp();
            let ago = Duration::try_from_secs_f64(secs_ago).unwrap_or_default();
            changed(
                change,
                Instant::now().checked_sub(ago).unwrap_or_else(Instant::now),
            );
        }
    };
    // One for the other apps and one for mojiroku itself.
    let elsewhere = RcBlock::new(follow.clone());
    let here = RcBlock::new(move |event: NonNull<NSEvent>| {
        follow(event);
        event.as_ptr()
    });
    MONITORS.with_borrow_mut(|monitors| {
        monitors.extend(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            mask, &elsewhere,
        ));
        // SAFETY: the block returns the event it was given.
        monitors
            .extend(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &here) });
    });
}

fn remove_monitors() {
    for monitor in MONITORS.take() {
        // SAFETY: NSEvent made this monitor, and it is removed only once.
        unsafe { NSEvent::removeMonitor(&monitor) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT_COMMAND: Modifier = Modifier {
        code: 54,
        // With the bits for "any ⌘" and "an event", as macOS sends them.
        flags: 0x10_0110,
    };
    const NO_MODIFIER: Modifier = Modifier {
        code: 54,
        flags: 0x100,
    };

    /// Left ⇧ and the right ⌘.
    const SHIFT_TOO: Modifier = Modifier {
        code: 56,
        flags: 0x12_0112,
    };

    fn changes(inputs: &[(f64, Modifier)]) -> Vec<Option<Change>> {
        let mut watch = Watch {
            key: HeldKey::RightCommand,
            since: None,
        };
        inputs
            .iter()
            .map(|&(now, modifier)| watch.next(modifier, now))
            .collect()
    }

    #[test]
    fn a_key_held_alone_starts_and_ends() {
        assert_eq!(
            changes(&[(0.0, RIGHT_COMMAND), (3.0, NO_MODIFIER)]),
            [Some(Change::Pressed), Some(Change::Released)]
        );
    }

    #[test]
    fn a_shortcut_is_no_dictation() {
        // ⌘⇧, and then the key alone.
        assert_eq!(
            changes(&[
                (0.0, RIGHT_COMMAND),
                (0.2, SHIFT_TOO),
                (0.4, NO_MODIFIER),
                (1.0, RIGHT_COMMAND),
            ]),
            [
                Some(Change::Pressed),
                Some(Change::Shortcut),
                None,
                Some(Change::Pressed)
            ]
        );
        // Left ⇧ first.
        let with_shift = Modifier {
            code: 54,
            ..SHIFT_TOO
        };
        assert_eq!(changes(&[(0.0, with_shift)]), [None]);
    }

    #[test]
    fn a_slip_while_speaking_loses_nothing() {
        assert_eq!(
            changes(&[(0.0, RIGHT_COMMAND), (5.0, SHIFT_TOO), (9.0, NO_MODIFIER)]),
            [Some(Change::Pressed), None, Some(Change::Released)]
        );
    }
}
