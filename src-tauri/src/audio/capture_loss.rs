//! Notice when ScreenCaptureKit loses the sound of an app (ADR-0078).
//!
//! When the app that plays sound stands still for about 0.1 s, the capture can go on without it:
//! callbacks keep coming, but they hold exact zeros, or sound chopped into pieces between exact
//! zeros. `system_audio.rs` then sets up the sound of the stream again, which takes about 0.1 s.
//! No OS calls here, so the tests need no Mac.

use std::collections::VecDeque;

/// A sample louder than this (-60 dBFS) next to exact zeros is a cut, not a fade.
const CUT_LEVEL: f32 = 1e-3;
/// Next to: loud sound passes through zero all the time, and a filter rings a little after a cut.
const NEXT_TO_SECS: f64 = 0.005;
/// In a fade this part is much quieter than the time before it: a quarter in a straight one.
const FADE_SECS: f64 = 0.02;
const FADE_SHARE: f32 = 0.5;
/// Exact zeros this long right after a cut are suspicious.
const AFTER_CUT_SECS: f64 = 0.5;
/// Exact zeros this long after a fade are suspicious: the loss may have begun between two words.
const AFTER_FADE_SECS: f64 = 3.0;
/// Chopped sound: this many holes within a second. Losses had 40 or more.
const HOLES_PER_SEC: usize = 10;
/// Length of a hole in samples at 48 kHz. Losses had holes of 11 to about 1,500 samples.
const HOLE_SAMPLES: std::ops::RangeInclusive<u64> = 8..=4_800;
/// Report a loss at most this often while there is sound.
const RETRY_SECS: f64 = 10.0;
/// In a long silence look again this often: a loss that begins there cannot be heard.
const SILENT_RETRY_SECS: f64 = 30.0;
/// Setting up the sound again left gaps of about 0.1 s. Shorter ones than this are jitter, and
/// longer ones than a minute mean that the times cannot be compared.
const MIN_GAP_SECS: f64 = 0.01;
const MAX_GAP_SECS: f64 = 60.0;
/// Go on filling gaps this long after the repair: blocks may still be on their way.
const SETTLE_SECS: f64 = 1.0;

/// Watch the samples for lost sound.
struct LossDetector {
    rate: f64,
    /// Samples seen so far.
    position: u64,
    last_report: Option<u64>,
    /// Whether there was any sound since the last report.
    heard: bool,
    /// Exact zeros up to now, and the `FADE_SECS` before them.
    zeros: u64,
    recent: VecDeque<f32>,
    /// Where the holes of the last second ended.
    holes: VecDeque<u64>,
}

impl LossDetector {
    fn new(rate: u32) -> Self {
        Self {
            rate: rate as f64,
            position: 0,
            last_report: None,
            heard: false,
            zeros: 0,
            recent: VecDeque::new(),
            holes: VecDeque::new(),
        }
    }

    /// The loudest sample in this time before the zeros.
    fn loudest(&self, secs: f64) -> f32 {
        let samples = self.recent.iter().rev().take((secs * self.rate) as usize);
        samples.fold(0.0, |loudest, sample| loudest.max(sample.abs()))
    }

    /// Whether the sound was loud right before the zeros and did not fade.
    fn was_cut(&self) -> bool {
        let last = self.loudest(NEXT_TO_SECS);
        last > CUT_LEVEL && last > FADE_SHARE * self.loudest(FADE_SECS)
    }

    /// Keep a sample that is not zero, and the zeros before it.
    fn keep(&mut self, sample: f32) {
        let size = (FADE_SECS * self.rate) as usize;
        let zeros = std::iter::repeat_n(0.0, size.min(self.zeros as usize));
        self.recent.extend(zeros.chain([sample]));
        self.recent.drain(..self.recent.len().saturating_sub(size));
    }

    /// Take the next samples. True when the sound seems lost.
    fn push(&mut self, samples: &[f32]) -> bool {
        for &sample in samples {
            self.position += 1;
            if sample == 0.0 {
                self.zeros += 1;
                continue;
            }
            let is_loud = |sample: f32| sample.abs() > CUT_LEVEL;
            if HOLE_SAMPLES.contains(&self.zeros)
                && (is_loud(sample) || self.recent.back().is_some_and(|&last| is_loud(last)))
            {
                self.holes.push_back(self.position);
            }
            self.keep(sample);
            self.heard = true;
            self.zeros = 0;
        }
        let second_ago = self.position.saturating_sub(self.rate as u64);
        while self.holes.front().is_some_and(|&end| end < second_ago) {
            self.holes.pop_front();
        }

        let silent = self.zeros as f64 / self.rate;
        let is_silent = silent >= AFTER_FADE_SECS || silent >= AFTER_CUT_SECS && self.was_cut();
        let wait = if self.holes.len() >= HOLES_PER_SEC || (self.heard && is_silent) {
            RETRY_SECS
        } else if silent >= SILENT_RETRY_SECS {
            SILENT_RETRY_SECS
        } else {
            return false;
        };
        if self
            .last_report
            .is_some_and(|at| ((self.position - at) as f64) < wait * self.rate)
        {
            return false;
        }
        self.last_report = Some(self.position);
        self.heard = false;
        self.holes.clear();
        true
    }
}

/// The captured sound on its way to the recording.
pub struct CaptureWatch {
    loss: LossDetector,
    /// Host time in samples at which the next block should start.
    next_at: Option<i64>,
    /// The capture is being set up again, so gaps are missing time and are filled.
    repairing: bool,
    /// Samples for which gaps are still filled after the repair.
    settling: i64,
}

impl CaptureWatch {
    pub fn new(rate: u32) -> Self {
        Self {
            loss: LossDetector::new(rate),
            next_at: None,
            repairing: false,
            settling: 0,
        }
    }

    /// How loud the sound was in the last 0.1, 1, 5 and 20 ms before the zeros, for the log.
    #[cfg(target_os = "macos")]
    pub fn before_zeros(&self) -> [f32; 4] {
        [0.0001, 0.001, NEXT_TO_SECS, FADE_SECS].map(|secs| self.loss.loudest(secs))
    }

    /// Call this before the capture is set up again.
    pub fn repair_begins(&mut self) {
        self.repairing = true;
    }

    /// Call this afterwards, also when it failed.
    pub fn repair_ended(&mut self) {
        self.repairing = false;
        self.settling = (SETTLE_SECS * self.loss.rate) as i64;
    }

    /// Take a block that starts at `at` (host time in samples). Returns the samples to record and
    /// whether the sound seems lost.
    pub fn accept(&mut self, at: Option<i64>, mut samples: Vec<f32>) -> (Vec<f32>, bool) {
        let length = samples.len() as i64;
        let fill = self.repairing || self.settling > 0;
        if let (true, Some(at), Some(next_at)) = (fill, at, self.next_at) {
            let gap = (at - next_at) as f64 / self.loss.rate;
            if gap > MIN_GAP_SECS && gap <= MAX_GAP_SECS {
                samples.splice(..0, std::iter::repeat_n(0.0, (at - next_at) as usize));
            }
        }
        if !self.repairing {
            self.settling = (self.settling - length).max(0);
        }
        self.next_at = at.map(|at| at + length);
        let lost = self.loss.push(&samples);
        (samples, lost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const BLOCK: usize = 960;

    /// Repeatable noise between -level and level, never exactly zero.
    fn noise(secs: f64, level: f32) -> Vec<f32> {
        let mut state = 0x2545_f491u32;
        (0..(secs * RATE as f64) as usize)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let value = (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * level;
                if value == 0.0 {
                    level
                } else {
                    value
                }
            })
            .collect()
    }

    fn silence(secs: f64) -> Vec<f32> {
        vec![0.0; (secs * RATE as f64) as usize]
    }

    /// Sound that ends in a fade, like a word before a pause.
    fn word(secs: f64) -> Vec<f32> {
        let mut out = noise(secs, 0.2);
        let fade = RATE as usize / 10;
        let start = out.len() - fade;
        for (i, sample) in out[start..].iter_mut().enumerate() {
            *sample *= (1.0 - i as f32 / fade as f32).powi(4);
        }
        *out.last_mut().unwrap() = 1e-5;
        out
    }

    /// Replace `hole` of every `period` samples with zeros.
    fn chopped(secs: f64, period: usize, hole: usize) -> Vec<f32> {
        let mut out = noise(secs, 0.2);
        for (i, sample) in out.iter_mut().enumerate() {
            if i % period < hole {
                *sample = 0.0;
            }
        }
        out
    }

    /// The seconds at which the detector reported a loss.
    fn reports(parts: &[Vec<f32>]) -> Vec<f64> {
        let mut detector = LossDetector::new(RATE);
        let all = parts.concat();
        all.chunks(BLOCK)
            .enumerate()
            .filter(|(_, block)| detector.push(block))
            .map(|(i, _)| ((i + 1) * BLOCK) as f64 / RATE as f64)
            .collect()
    }

    fn assert_near(found: &[f64], expected: &[f64]) {
        assert_eq!(found.len(), expected.len(), "{found:?} is not {expected:?}");
        for (a, b) in found.iter().zip(expected) {
            assert!((a - b).abs() < 0.1, "{found:?} is not {expected:?}");
        }
    }

    #[test]
    fn sound_and_short_pauses_are_left_alone() {
        assert_near(&reports(&[noise(20.0, 0.2)]), &[]);
        assert_near(
            &reports(&[word(4.0), silence(2.5), word(4.0), silence(2.5)]),
            &[],
        );
    }

    #[test]
    fn a_quiet_room_in_16_bit_has_zeros_but_no_holes() {
        let quiet: Vec<f32> = noise(20.0, 1.2 / 32_768.0)
            .iter()
            .map(|s| (s * 32_768.0).trunc() / 32_768.0)
            .collect();
        assert!(quiet.iter().filter(|s| **s == 0.0).count() > quiet.len() / 2);
        assert_near(&reports(&[quiet]), &[]);
    }

    #[test]
    fn sound_cut_off_in_the_middle_is_reported_after_half_a_second() {
        assert_near(&reports(&[noise(5.0, 0.2), silence(4.0)]), &[5.5]);
    }

    #[test]
    fn a_cut_counts_also_where_the_sound_passes_through_zero() {
        let ringing: Vec<f32> = (0..100).map(|i| 9e-4 / (i + 1) as f32).collect();
        assert_near(&reports(&[noise(5.0, 0.2), ringing, silence(4.0)]), &[5.5]);
    }

    #[test]
    fn sound_that_faded_is_reported_after_three_seconds() {
        assert_near(&reports(&[word(5.0), silence(4.0)]), &[8.0]);
    }

    #[test]
    fn a_short_straight_fade_is_no_cut() {
        for ms in [20, 50, 100] {
            let mut sound = noise(5.0, 0.2);
            let (fade, start) = (RATE as usize * ms / 1000, sound.len());
            for (i, sample) in sound[start - fade..].iter_mut().enumerate() {
                *sample *= 1.0 - i as f32 / fade as f32;
            }
            assert_near(&reports(&[sound, silence(4.0)]), &[8.0]);
        }
    }

    #[test]
    fn chopped_sound_is_reported_within_a_second() {
        // Period and hole as measured on the CI Mac after a pause (samples at 48 kHz).
        for (period, hole) in [(512, 138), (512, 11), (512, 86), (1024, 512), (1536, 1151)] {
            let found = reports(&[noise(5.0, 0.2), chopped(3.0, period, hole)]);
            assert_eq!(found.len(), 1, "period {period}, hole {hole}: {found:?}");
            assert!(found[0] < 6.0, "period {period}, hole {hole}: {found:?}");
        }
    }

    #[test]
    fn it_is_not_reported_again_at_once() {
        // Still chopped after a new setup, so the sound itself is.
        assert_near(&reports(&[chopped(25.0, 512, 138)]), &[0.1, 10.1, 20.1]);
    }

    #[test]
    fn a_long_silence_is_looked_at_every_half_minute() {
        assert_near(&reports(&[silence(70.0)]), &[30.0, 60.0]);
        assert_near(&reports(&[word(5.0), silence(65.0)]), &[8.0, 38.0, 68.0]);
    }

    fn block(value: f32) -> Vec<f32> {
        vec![value; BLOCK]
    }

    /// Hand over a block that starts `gap` samples after the end of the last one. Returns how many
    /// zeros were put before it.
    fn after_gap(watch: &mut CaptureWatch, at: &mut i64, gap: i64) -> usize {
        *at += gap;
        let samples = watch.accept(Some(*at), block(0.1)).0;
        *at += BLOCK as i64;
        assert!(samples.ends_with(&block(0.1)));
        let filled = samples.len() - BLOCK;
        assert!(samples[..filled].iter().all(|&sample| sample == 0.0));
        filled
    }

    #[test]
    fn every_gap_of_a_repair_is_filled() {
        let mut watch = CaptureWatch::new(RATE);
        let at = &mut 5_000;
        assert_eq!(after_gap(&mut watch, at, 0), 0);
        watch.repair_begins();
        // Blocks still come at first, and one of them may be late.
        assert_eq!(after_gap(&mut watch, at, 0), 0);
        assert_eq!(after_gap(&mut watch, at, 720), 720);
        assert_eq!(after_gap(&mut watch, at, 4_672), 4_672);
        watch.repair_ended();
        assert_eq!(after_gap(&mut watch, at, 4_672), 4_672);
        for _ in 0..RATE as usize / BLOCK {
            assert_eq!(after_gap(&mut watch, at, 0), 0);
        }
        assert_eq!(after_gap(&mut watch, at, 4_672), 0);
    }

    #[test]
    fn other_gaps_are_left_as_they_are() {
        let mut watch = CaptureWatch::new(RATE);
        let at = &mut 5_000;
        assert_eq!(after_gap(&mut watch, at, 0), 0);
        assert_eq!(after_gap(&mut watch, at, 4_672), 0);
        watch.repair_begins();
        for other in [None, Some(5_000), Some(900_000_000)] {
            assert_eq!(watch.accept(other, block(0.1)).0, block(0.1), "{other:?}");
        }
    }

    #[test]
    fn lost_sound_is_reported_once() {
        let mut watch = CaptureWatch::new(RATE);
        let all = [noise(2.0, 0.2), silence(3.0)].concat();
        let lost = all
            .chunks(BLOCK)
            .filter(|samples| watch.accept(None, samples.to_vec()).1)
            .count();
        assert_eq!(lost, 1);
    }
}
