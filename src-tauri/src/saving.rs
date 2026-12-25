//! Quitting waits for a recording that is being saved. After Stop, its audio, captions and entry are
//! written one after the other, and an app that ends in between loses the recording.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Longer than the last run of the live captions and the mix of a long meeting take. A save that
/// hangs must not keep the app from quitting for good.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

static SAVES: Saves = Saves {
    running: Mutex::new(0),
    ended: Condvar::new(),
};

struct Saves {
    running: Mutex<usize>,
    ended: Condvar,
}

/// A save runs until this is dropped, also when it ends with an error.
#[must_use]
pub struct Saving(&'static Saves);

/// Call it before the recording stops, and keep the result until it is saved.
pub fn begin() -> Saving {
    SAVES.begin()
}

/// Wait until nothing is being saved.
pub fn wait() {
    if !SAVES.wait(LONGEST_WAIT) {
        eprintln!("quit while a recording was still being saved");
    }
}

impl Saves {
    fn running(&self) -> MutexGuard<'_, usize> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&'static self) -> Saving {
        *self.running() += 1;
        Saving(self)
    }

    /// `false` when a save still runs after `limit`.
    fn wait(&self, limit: Duration) -> bool {
        let (running, _) = self
            .ended
            .wait_timeout_while(self.running(), limit, |running| *running > 0)
            .unwrap_or_else(PoisonError::into_inner);
        *running == 0
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        *self.0.running() -= 1;
        self.0.ended.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quitting_waits_until_the_last_save_ends() {
        static SAVES: Saves = Saves {
            running: Mutex::new(0),
            ended: Condvar::new(),
        };
        assert!(SAVES.wait(Duration::ZERO));
        let (first, second) = (SAVES.begin(), SAVES.begin());
        drop(first);
        assert!(!SAVES.wait(Duration::from_millis(10)));
        let quit = std::thread::spawn(|| SAVES.wait(Duration::from_secs(60)));
        drop(second);
        assert!(quit.join().unwrap());
    }
}
