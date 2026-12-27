//! One track from the sound of several output devices of Windows, as long as the time that passed.
//!
//! WASAPI loopback works for one device and hands out nothing while no app plays there. Without
//! filling, the track of the others would run ahead of the microphone. No OS calls here, so the
//! tests need no Windows.

use std::time::Duration;

/// This much missing sound is filled. Less is jitter: a late block brings its sound along, and
/// filling would add time that never passed. What is missing adds up until it reaches this.
const PAUSE: Duration = Duration::from_millis(300);
/// `tick` comes ten times a second, so after a step this long the PC was asleep. The microphone
/// recorded nothing either, and the track leaves that time out.
const ASLEEP: Duration = Duration::from_secs(5);

pub(crate) struct Timeline {
    rate: f64,
    /// The time of the last call, and how much of it counts.
    seen: Duration,
    passed: Duration,
    outputs: Vec<Output>,
    /// Samples handed out so far.
    done: u64,
    /// The sound after `done`, to which an output may still add.
    mixed: Vec<f32>,
}

struct Output {
    id: u64,
    /// The recording has the sound or silence of this output up to here, in samples.
    until: u64,
    /// Sound is surely missing before the next block, so fill the gap however short it is.
    gap: bool,
}

/// Every `now` is the time since the start of the recording. The returned samples come next in the
/// recording.
impl Timeline {
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            seen: Duration::ZERO,
            passed: Duration::ZERO,
            outputs: Vec::new(),
            done: 0,
            mixed: Vec::new(),
        }
    }

    pub(crate) fn open(&mut self, id: u64) {
        self.outputs.push(Output {
            id,
            until: self.done,
            gap: true,
        });
    }

    pub(crate) fn close(&mut self, id: u64) {
        self.outputs.retain(|output| output.id != id);
    }

    /// A block of sound from the output `id` has just arrived.
    pub(crate) fn block(&mut self, id: u64, now: Duration, sound: &[f32]) -> Vec<f32> {
        let now = self.position(now);
        let pause = self.samples(PAUSE);
        let Some(output) = self.outputs.iter_mut().find(|output| output.id == id) else {
            return Vec::new();
        };
        let length = sound.len() as u64;
        let missing = now.saturating_sub(length).saturating_sub(output.until);
        if std::mem::take(&mut output.gap) || missing >= pause {
            output.until += missing;
        }
        let at = (output.until - self.done) as usize;
        output.until += length;
        if self.mixed.len() < at + sound.len() {
            self.mixed.resize(at + sound.len(), 0.0);
        }
        for (sum, sample) in self.mixed[at..].iter_mut().zip(sound) {
            *sum += sample;
        }
        self.ready(now)
    }

    /// Call this all the time, so that the recording goes on where no block comes.
    pub(crate) fn tick(&mut self, now: Duration) -> Vec<f32> {
        let now = self.position(now);
        let pause = self.samples(PAUSE);
        for output in &mut self.outputs {
            if now.saturating_sub(output.until) >= pause {
                output.until = now;
                // The next block may begin right after this.
                output.gap = true;
            }
        }
        self.ready(now)
    }

    /// The rest, after every output is closed.
    pub(crate) fn finish(&mut self, now: Duration) -> Vec<f32> {
        let now = self.position(now);
        self.take(now.max(self.done + self.mixed.len() as u64))
    }

    fn position(&mut self, now: Duration) -> u64 {
        let step = now.saturating_sub(self.seen);
        self.seen = self.seen.max(now);
        if step < ASLEEP {
            self.passed += step;
        }
        self.samples(self.passed)
    }

    fn samples(&self, time: Duration) -> u64 {
        (time.as_secs_f64() * self.rate).round() as u64
    }

    /// What no output adds to any more.
    fn ready(&mut self, now: u64) -> Vec<f32> {
        let until = self.outputs.iter().map(|output| output.until).min();
        self.take(until.unwrap_or(now))
    }

    fn take(&mut self, until: u64) -> Vec<f32> {
        let length = until.saturating_sub(self.done) as usize;
        if self.mixed.len() < length {
            self.mixed.resize(length, 0.0);
        }
        self.done += length as u64;
        self.mixed
            .drain(..length)
            .map(|sample| sample.clamp(-1.0, 1.0))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const BLOCK: [f32; 480] = [0.25; 480];

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn one_output() -> Timeline {
        let mut timeline = Timeline::new(RATE);
        timeline.open(1);
        timeline
    }

    fn silent(samples: &[f32]) -> usize {
        samples.iter().filter(|sample| **sample == 0.0).count()
    }

    #[test]
    fn steady_sound_gets_no_silence() {
        let mut timeline = one_output();
        let mut track = Vec::new();
        for n in 1..=1_000 {
            // Every block arrives a little early or late.
            track.extend(timeline.block(1, ms(n * 10 + n % 7), &BLOCK));
            track.extend(timeline.tick(ms(n * 10 + n % 7 + 2)));
        }
        assert!(silent(&track) <= 48, "{}", silent(&track));
        assert_eq!(track.len() - silent(&track), 1_000 * 480);
    }

    #[test]
    fn the_time_before_the_first_block_counts() {
        let mut timeline = one_output();
        let track = timeline.block(1, ms(60), &BLOCK);
        assert_eq!((track.len(), silent(&track)), (60 * 48, 50 * 48));
        assert_eq!(timeline.block(1, ms(70), &BLOCK), BLOCK);
    }

    #[test]
    fn a_long_pause_is_as_long_as_it_was() {
        let mut timeline = one_output();
        let mut track = timeline.block(1, ms(10), &BLOCK);
        for n in 1..100 {
            track.extend(timeline.tick(ms(10 + n * 100)));
        }
        track.extend(timeline.block(1, ms(9_990), &BLOCK));
        assert_eq!((track.len(), silent(&track)), (9_990 * 48, 9_970 * 48));
    }

    #[test]
    fn a_late_block_brings_its_sound_along() {
        let mut timeline = one_output();
        timeline.block(1, ms(10), &BLOCK);
        assert_eq!(silent(&timeline.block(1, ms(200), &BLOCK)), 0);
        assert_eq!(silent(&timeline.block(1, ms(200), &[0.25; 480 * 18])), 0);
    }

    #[test]
    fn short_dropouts_add_up() {
        let mut timeline = one_output();
        let mut length = 0;
        // Every second loses 100 ms.
        for second in 0..60 {
            for n in 1..=90 {
                let now = ms(second * 1_000 + n * 10);
                length += timeline.block(1, now, &BLOCK).len();
            }
        }
        let expected = 59_900 * 48;
        assert!(expected - length <= 300 * 48, "{length} of {expected}");
    }

    #[test]
    fn a_night_asleep_is_left_out() {
        let mut timeline = one_output();
        let mut length = timeline.block(1, ms(10), &BLOCK).len();
        length += timeline.tick(ms(8 * 3_600_000)).len();
        length += timeline.block(1, ms(8 * 3_600_000 + 10), &BLOCK).len();
        assert_eq!(length, 20 * 48);
    }

    #[test]
    fn a_call_in_the_headset_is_heard_while_the_speakers_are_silent() {
        let mut timeline = one_output();
        timeline.open(2);
        let mut track = Vec::new();
        for n in 1..=200 {
            track.extend(timeline.block(2, ms(n * 10), &BLOCK));
            track.extend(timeline.tick(ms(n * 10)));
        }
        timeline.close(1);
        timeline.close(2);
        track.extend(timeline.finish(ms(2_000)));
        assert_eq!((track.len(), silent(&track)), (2_000 * 48, 0));
    }

    #[test]
    fn two_outputs_that_play_at_once_are_added() {
        let mut timeline = one_output();
        timeline.open(2);
        assert!(timeline.block(1, ms(10), &BLOCK).is_empty());
        assert_eq!(timeline.block(2, ms(10), &BLOCK), [0.5; 480]);
    }

    #[test]
    fn the_track_goes_on_without_any_output() {
        let mut timeline = one_output();
        let mut length = timeline.block(1, ms(10), &BLOCK).len();
        timeline.close(1);
        assert!(timeline.block(1, ms(15), &BLOCK).is_empty());
        length += timeline.tick(ms(100)).len();
        timeline.open(2);
        length += timeline.block(2, ms(140), &BLOCK).len();
        assert_eq!(length, 140 * 48);
    }
}
