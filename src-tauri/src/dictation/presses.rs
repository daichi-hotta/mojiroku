//! What the presses of the dictation key mean. Held, it records until the release. Tapped twice, it
//! records until the next tap.
//!
//! Only times here, so that the tests need no keyboard.

use std::time::{Duration, Instant};

use super::held_key::{Change, SHORTCUT};

/// A key of its own is also part of shortcuts such as ⌘C, and fn has other uses too. The recording
/// starts after this time.
const HOLD: Duration = Duration::from_millis(200);
/// A shorter press is a tap, and one tap alone does nothing. Taps often take a little longer than
/// `HOLD`, so what looked held may turn out to be one.
const TAP: Duration = Duration::from_millis(350);
/// The second tap comes this soon after the first one, and a third one throws the recording away.
const AGAIN: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Meaning {
    /// The next moments will tell.
    Unclear,
    /// Records until the release.
    Held,
    /// Records until the next tap.
    HandsFree,
    /// The recording ended at this time.
    Finished(Instant),
    /// It was no dictation, or the user does not want it any more.
    Nothing,
}

#[derive(Clone, Copy)]
enum State {
    /// Down for the first or the second time.
    Down {
        down: Instant,
        second: bool,
    },
    /// Up after the first tap.
    Tapped {
        down: Instant,
    },
    /// `sure` once it can be no shortcut any more.
    Held {
        down: Instant,
        second: bool,
        sure: bool,
    },
    /// `tapped` is the second of the two taps, and `down` the press after it.
    HandsFree {
        tapped: Instant,
        down: Option<Instant>,
    },
    Over(Meaning),
}

pub(super) struct Presses<U> {
    /// Whether another key or the mouse was pressed between two times, as in ⌘C.
    used: U,
    state: State,
}

impl<U: Fn(Instant, Instant) -> bool> Presses<U> {
    pub(super) fn new(down: Instant, used: U) -> Self {
        let second = false;
        Self {
            used,
            state: State::Down { down, second },
        }
    }

    pub(super) fn meaning(&self) -> Meaning {
        match self.state {
            State::Down { .. } | State::Tapped { .. } => Meaning::Unclear,
            State::Held { .. } => Meaning::Held,
            State::HandsFree { .. } => Meaning::HandsFree,
            State::Over(meaning) => meaning,
        }
    }

    /// Whether the press can still turn out to be a tap or a shortcut.
    pub(super) fn is_sure(&self) -> bool {
        !matches!(
            self.state,
            State::Down { .. } | State::Tapped { .. } | State::Held { sure: false, .. }
        )
    }

    pub(super) fn throw_away(&mut self) {
        self.state = State::Over(Meaning::Nothing);
    }

    /// When the meaning changes without another press.
    pub(super) fn next_change(&self) -> Option<Instant> {
        match self.state {
            State::Down { down, .. } => Some(down + HOLD),
            State::Tapped { down } => Some(down + AGAIN),
            State::Held {
                down, sure: false, ..
            } => Some(down + SHORTCUT),
            _ => None,
        }
    }

    /// Nothing was pressed or released until `now`.
    pub(super) fn wait(&mut self, now: Instant) {
        while let Some(time) = self.next_change().filter(|&time| time <= now) {
            self.state = match self.state {
                State::Down { down, second } if !(self.used)(down, time) => State::Held {
                    down,
                    second,
                    sure: false,
                },
                State::Held { down, second, .. } if !(self.used)(down, time) => State::Held {
                    down,
                    second,
                    sure: true,
                },
                _ => State::Over(Meaning::Nothing),
            };
        }
    }

    pub(super) fn change(&mut self, change: Change, at: Instant) {
        self.wait(at);
        let nothing = State::Over(Meaning::Nothing);
        self.state = match (self.state, change) {
            (State::Tapped { .. }, Change::Pressed) => State::Down {
                down: at,
                second: true,
            },
            (State::Down { down, second } | State::Held { down, second, .. }, Change::Released)
                if at < down + TAP =>
            {
                match second {
                    _ if (self.used)(down, at) => nothing,
                    false => State::Tapped { down },
                    true => State::HandsFree {
                        tapped: down,
                        down: None,
                    },
                }
            }
            (State::Held { down, sure, .. }, Change::Released) => {
                match !sure && (self.used)(down, at) {
                    true => nothing,
                    false => State::Over(Meaning::Finished(at)),
                }
            }
            (State::Down { .. } | State::Held { sure: false, .. }, Change::Shortcut) => nothing,
            (State::HandsFree { tapped, .. }, Change::Pressed) => State::HandsFree {
                tapped,
                down: Some(at),
            },
            (State::HandsFree { tapped, down }, Change::Released | Change::Shortcut) => {
                match down {
                    Some(down) if change == Change::Released && !(self.used)(down, at) => {
                        match down < tapped + AGAIN && at < down + TAP {
                            true => nothing,
                            false => State::Over(Meaning::Finished(at)),
                        }
                    }
                    // The user may use shortcuts while they speak, also with this key.
                    _ => State::HandsFree { tapped, down: None },
                }
            }
            (state, _) => state,
        };
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;
    use Change::{Pressed, Released, Shortcut};
    use Meaning::{Finished, HandsFree, Held, Nothing, Unclear};

    fn at(milliseconds: u64) -> Instant {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        *START + Duration::from_millis(milliseconds)
    }

    /// The meaning at `end` after a first press at 0 and `changes`. Another key, such as C, goes down
    /// at the times in `others`.
    fn meaning(others: &[u64], changes: &[(u64, Change)], end: u64) -> Meaning {
        let used = |down: Instant, up: Instant| {
            others.iter().any(|&other| (down..up).contains(&at(other)))
        };
        let mut presses = Presses::new(at(0), used);
        for &(time, change) in changes {
            presses.change(change, at(time));
        }
        presses.wait(at(end));
        presses.meaning()
    }

    #[test]
    fn a_held_key_records_until_the_release() {
        assert_eq!(meaning(&[], &[], 199), Unclear);
        assert_eq!(meaning(&[], &[], 200), Held);
        assert_eq!(meaning(&[], &[(4000, Released)], 5000), Finished(at(4000)));
        // The thread may have been busy with the microphone and look only later.
        assert_eq!(meaning(&[], &[(400, Released)], 900), Finished(at(400)));
    }

    #[test]
    fn a_slow_tap_looks_held_at_first() {
        let taps = [(300, Released), (450, Pressed), (790, Released)];
        assert_eq!(meaning(&[], &[], 299), Held);
        assert_eq!(meaning(&[], &taps[..1], 300), Unclear);
        assert_eq!(meaning(&[], &taps[..1], 500), Nothing);
        assert_eq!(meaning(&[], &taps[..2], 700), Held);
        assert_eq!(meaning(&[], &taps, 790), HandsFree);
        // The release arrives after the thread has looked at the clock.
        let mut presses = Presses::new(at(0), |_, _| false);
        presses.wait(at(230));
        presses.change(Released, at(120));
        assert_eq!(presses.meaning(), Unclear);
    }

    #[test]
    fn a_shortcut_is_no_dictation() {
        assert_eq!(meaning(&[100], &[(150, Released)], 150), Nothing);
        assert_eq!(meaning(&[100], &[], 200), Nothing);
        // A slow ⌘C, held on or not.
        assert_eq!(meaning(&[600], &[(800, Released)], 800), Nothing);
        assert_eq!(meaning(&[600], &[], 1000), Nothing);
        // ⌘⇧4.
        assert_eq!(meaning(&[], &[(400, Shortcut)], 400), Nothing);
        // Later it is a slip, and what was said must not get lost.
        let slip = [(3000, Released)];
        assert_eq!(meaning(&[1500], &slip, 3000), Finished(at(3000)));
    }

    #[test]
    fn one_tap_does_nothing() {
        assert_eq!(meaning(&[], &[(100, Released)], 499), Unclear);
        assert_eq!(meaning(&[], &[(100, Released)], 500), Nothing);
        let too_late = [(100, Released), (600, Pressed), (700, Released)];
        assert_eq!(meaning(&[], &too_late, 900), Nothing);
    }

    #[test]
    fn two_taps_record_until_the_next_one() {
        let taps = [(90, Released), (250, Pressed), (340, Released)];
        assert_eq!(meaning(&[], &taps[..2], 300), Unclear);
        assert_eq!(meaning(&[], &taps, 340), HandsFree);
        assert_eq!(meaning(&[], &taps, 600_000), HandsFree);
        let end = [&taps[..], &[(9000, Pressed), (9100, Released)]].concat();
        assert_eq!(meaning(&[], &end, 9100), Finished(at(9100)));
        // Also when the last press takes longer.
        let slow = [&taps[..], &[(9000, Pressed), (9900, Released)]].concat();
        assert_eq!(meaning(&[], &slow, 9900), Finished(at(9900)));
        // ⌘C and ⌘V in a hurry are no taps.
        assert_eq!(meaning(&[50, 300], &taps, 340), Nothing);
        assert_eq!(meaning(&[300], &taps, 340), Nothing);
    }

    #[test]
    fn the_second_press_can_be_held() {
        let held = [(90, Released), (250, Pressed)];
        assert_eq!(meaning(&[], &held, 450), Held);
        let end = [&held[..], &[(3000, Released)]].concat();
        assert_eq!(meaning(&[], &end, 3000), Finished(at(3000)));
    }

    #[test]
    fn a_third_tap_throws_it_away() {
        let taps = [(90, Released), (250, Pressed), (340, Released)];
        let third = [&taps[..], &[(500, Pressed), (580, Released)]].concat();
        assert_eq!(meaning(&[], &third, 580), Nothing);
        // Somebody who holds the key speaks.
        let held = [&taps[..], &[(500, Pressed), (4000, Released)]].concat();
        assert_eq!(meaning(&[], &held, 4000), Finished(at(4000)));
    }

    #[test]
    fn typing_and_shortcuts_do_not_end_it() {
        let taps = [(90, Released), (250, Pressed), (340, Released)];
        // Typing, and then ⌘C with the same ⌘.
        let copy = [&taps[..], &[(9000, Pressed), (9300, Released)]].concat();
        assert_eq!(meaning(&[2000, 2100, 9100], &copy, 9300), HandsFree);
        // ⌘⇧4, of which the release does not come.
        let screenshot = [&taps[..], &[(9000, Pressed), (9100, Shortcut)]].concat();
        assert_eq!(meaning(&[], &screenshot, 9300), HandsFree);
        let end = [&screenshot[..], &[(12_000, Pressed), (12_080, Released)]].concat();
        assert_eq!(meaning(&[], &end, 12_080), Finished(at(12_080)));
    }

    #[test]
    fn it_is_sure_once_it_can_be_no_shortcut() {
        let sure = |changes: &[(u64, Change)], end| {
            let mut presses = Presses::new(at(0), |_, _| false);
            for &(time, change) in changes {
                presses.change(change, at(time));
            }
            presses.wait(at(end));
            presses.is_sure()
        };
        assert!(!sure(&[], 999));
        assert!(sure(&[], 1000));
        assert!(sure(
            &[(90, Released), (250, Pressed), (340, Released)],
            340
        ));
    }
}
