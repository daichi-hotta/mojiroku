//! Keeps the captured sound of Windows as long as the time that passed.
//!
//! WASAPI loopback hands out nothing while no app plays, and nothing between the end of one output
//! device and the start of the next. Without filling, the track of the others would run ahead of the
//! microphone. No OS calls here, so the tests need no Windows.

use std::time::Duration;

/// A pause this long is missing sound. Shorter ones are jitter: a late block brings its sound along,
/// and filling would add time that never passed.
const PAUSE: Duration = Duration::from_millis(300);

pub(crate) struct Timeline {
    rate: f64,
    /// Up to here the recording has sound or silence, measured from its start.
    filled_to: Duration,
    /// Sound is surely missing before the next block, so fill the gap however short it is.
    gap: bool,
}

impl Timeline {
    /// The capture starts now, and its first block is still to come.
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            filled_to: Duration::ZERO,
            gap: true,
        }
    }

    /// The device went away or changed.
    pub(crate) fn interrupted(&mut self) {
        self.gap = true;
    }

    /// Samples of silence to put before a block of `length` samples that arrives at `now`.
    pub(crate) fn before_block(&mut self, now: Duration, length: usize) -> usize {
        let length = Duration::from_secs_f64(length as f64 / self.rate);
        let missing = now.saturating_sub(length).saturating_sub(self.filled_to);
        let fill = std::mem::take(&mut self.gap) || missing >= PAUSE;
        self.filled_to = now;
        if fill {
            self.samples(missing)
        } else {
            0
        }
    }

    /// Samples of silence to add at `now` because no block comes.
    pub(crate) fn without_block(&mut self, now: Duration) -> usize {
        let missing = now.saturating_sub(self.filled_to);
        if missing < PAUSE {
            return 0;
        }
        self.filled_to = now;
        // The next block may begin right after this.
        self.gap = true;
        self.samples(missing)
    }

    fn samples(&self, time: Duration) -> usize {
        (time.as_secs_f64() * self.rate).round() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const BLOCK: usize = 480;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn steady_sound_gets_no_silence() {
        let mut timeline = Timeline::new(RATE);
        for n in 1..=1_000 {
            // Every block arrives a little early or late.
            let now = ms(n * 10 + n % 7);
            let silence = timeline.before_block(now, BLOCK);
            assert!(silence <= 48, "{silence} at block {n}");
            assert_eq!(timeline.without_block(now + ms(5)), 0);
        }
    }

    #[test]
    fn the_time_before_the_first_block_counts() {
        let mut timeline = Timeline::new(RATE);
        assert_eq!(timeline.before_block(ms(60), BLOCK), 50 * 48);
        assert_eq!(timeline.before_block(ms(70), BLOCK), 0);
    }

    #[test]
    fn a_long_pause_is_as_long_as_it_was() {
        let mut timeline = Timeline::new(RATE);
        timeline.before_block(ms(10), BLOCK);
        let mut silence = 0;
        for n in 1..100 {
            silence += timeline.without_block(ms(10 + n * 100));
        }
        silence += timeline.before_block(ms(9_990), BLOCK);
        assert_eq!(silence, (9_990 - 10 - 10) * 48);
    }

    #[test]
    fn a_short_gap_of_another_device_is_filled() {
        let mut timeline = Timeline::new(RATE);
        timeline.before_block(ms(10), BLOCK);
        timeline.interrupted();
        assert_eq!(timeline.before_block(ms(140), BLOCK), 120 * 48);
    }

    #[test]
    fn a_late_block_brings_its_sound_along() {
        let mut timeline = Timeline::new(RATE);
        timeline.before_block(ms(10), BLOCK);
        assert_eq!(timeline.before_block(ms(200), BLOCK), 0);
        assert_eq!(timeline.before_block(ms(200), BLOCK * 18), 0);
    }
}
