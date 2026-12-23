//! One key held alone, such as the right ⌘. The global shortcuts of macOS need a second key, so
//! this follows the keyboard events of all apps. macOS sends those only with the permission that
//! dictation needs for typing anyway.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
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
const SHORTCUT_SECS: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Pressed,
    Released,
    /// The key belongs to a shortcut of another app.
    Shortcut,
}

/// What the keyboard and the mouse do.
#[derive(Clone, Copy)]
enum Input {
    Modifier {
        code: u16,
        flags: usize,
    },
    /// Any other key, or a click.
    Other,
}

struct Watch {
    key: HeldKey,
    /// When the key went down alone.
    since: Option<f64>,
}

impl Watch {
    fn next(&mut self, input: Input, now: f64) -> Option<Change> {
        let Some(since) = self.since else {
            let alone = matches!(input, Input::Modifier { code, flags }
                if code == self.key.code() && flags & ALL_MODIFIERS == self.key.flag());
            self.since = alone.then_some(now);
            return alone.then_some(Change::Pressed);
        };
        if let Input::Modifier { code, .. } = input {
            if code == self.key.code() {
                self.since = None;
                return Some(Change::Released);
            }
        }
        if now - since < SHORTCUT_SECS {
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

/// Calls `changed` on the main thread, as soon as the permission is there.
pub(super) fn watch(
    app: &AppHandle,
    key: HeldKey,
    changed: impl Fn(Change) + Clone + Send + 'static,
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

pub(super) fn stop_watching(app: &AppHandle) {
    NEWEST.fetch_add(1, Ordering::SeqCst);
    let _ = app.run_on_main_thread(remove_monitors);
}

fn add_monitors(key: HeldKey, changed: impl Fn(Change) + Clone + 'static) {
    let mask = NSEventMask::FlagsChanged | NSEventMask::KeyDown | NSEventMask::LeftMouseDown;
    let watch = std::rc::Rc::new(RefCell::new(Watch { key, since: None }));
    let follow = move |event: NonNull<NSEvent>| {
        // SAFETY: AppKit passes a valid event.
        let event = unsafe { event.as_ref() };
        let input = match event.r#type() {
            NSEventType::FlagsChanged => Input::Modifier {
                code: event.keyCode(),
                flags: event.modifierFlags().0,
            },
            _ => Input::Other,
        };
        let change = watch.borrow_mut().next(input, event.timestamp());
        if let Some(change) = change {
            changed(change);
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

    const RIGHT_COMMAND: Input = Input::Modifier {
        code: 54,
        // With the bits for "any ⌘" and "an event", as macOS sends them.
        flags: 0x10_0110,
    };
    const NO_MODIFIER: Input = Input::Modifier {
        code: 54,
        flags: 0x100,
    };

    fn changes(inputs: &[(f64, Input)]) -> Vec<Option<Change>> {
        let mut watch = Watch {
            key: HeldKey::RightCommand,
            since: None,
        };
        inputs
            .iter()
            .map(|&(now, input)| watch.next(input, now))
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
        // ⌘C, and then the key alone.
        assert_eq!(
            changes(&[
                (0.0, RIGHT_COMMAND),
                (0.2, Input::Other),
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
        let with_shift = Input::Modifier {
            code: 54,
            flags: 0x12_0112,
        };
        assert_eq!(changes(&[(0.0, with_shift)]), [None]);
        assert_eq!(changes(&[(0.0, Input::Other)]), [None]);
    }

    #[test]
    fn a_slip_while_speaking_loses_nothing() {
        assert_eq!(
            changes(&[
                (0.0, RIGHT_COMMAND),
                (5.0, Input::Other),
                (9.0, NO_MODIFIER)
            ]),
            [Some(Change::Pressed), None, Some(Change::Released)]
        );
    }
}
