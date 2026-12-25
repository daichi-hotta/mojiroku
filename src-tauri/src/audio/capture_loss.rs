//! Notice when ScreenCaptureKit loses the sound of an app, and join a fresh stream to the recording
//! without a break (ADR-0078).
//!
//! When the app that plays sound stands still for about 0.1 s, the running stream can go on without
//! it: callbacks keep coming, but they hold exact zeros, or sound chopped into pieces between exact
//! zeros. A stream opened afterwards gets the sound. No OS calls here, so the tests need no Mac.

use std::collections::VecDeque;

/// A sample louder than this (-60 dBFS) next to exact zeros is a cut, not a fade.
const CUT_LEVEL: f32 = 1e-3;
/// Exact zeros this long right after a cut are suspicious.
const AFTER_CUT_SECS: f64 = 0.5;
/// Exact zeros this long after a fade are suspicious: the loss may have begun between two words.
const AFTER_FADE_SECS: f64 = 3.0;
/// Chopped sound: this many holes within a second. Losses had 40 or more.
const HOLES_PER_SEC: usize = 10;
/// Length of a hole in samples at 48 kHz. Losses had holes of 11 to about 1,500 samples.
const HOLE_SAMPLES: std::ops::RangeInclusive<u64> = 8..=4_800;
/// Ask for a fresh stream at most this often while there is sound.
const RETRY_SECS: f64 = 10.0;
/// In a long silence look again this often: a loss that begins there cannot be heard.
const SILENT_RETRY_SECS: f64 = 30.0;
/// Two streams share the host clock. A larger distance than this means the times cannot be compared.
const MAX_SHIFT_SECS: f64 = 1.0;

/// Watch the recorded samples for lost sound.
struct LossDetector {
    rate: f64,
    /// Samples seen so far.
    position: u64,
    last_try: Option<u64>,
    /// Whether there was any sound since the last try.
    heard: bool,
    /// Exact zeros up to now, and the sample before them.
    zeros: u64,
    before_zeros: f32,
    /// Where the holes of the last second ended.
    holes: VecDeque<u64>,
}

impl LossDetector {
    fn new(rate: u32) -> Self {
        Self {
            rate: rate as f64,
            position: 0,
            last_try: None,
            heard: false,
            zeros: 0,
            before_zeros: 0.0,
            holes: VecDeque::new(),
        }
    }

    /// Take the next samples. True when a fresh stream should be opened now.
    fn push(&mut self, samples: &[f32]) -> bool {
        for &sample in samples {
            self.position += 1;
            if sample == 0.0 {
                self.zeros += 1;
                continue;
            }
            if HOLE_SAMPLES.contains(&self.zeros)
                && self.before_zeros.abs().max(sample.abs()) > CUT_LEVEL
            {
                self.holes.push_back(self.position);
            }
            self.heard = true;
            self.zeros = 0;
            self.before_zeros = sample;
        }
        let second_ago = self.position.saturating_sub(self.rate as u64);
        while self.holes.front().is_some_and(|&end| end < second_ago) {
            self.holes.pop_front();
        }

        let silent = self.zeros as f64 / self.rate;
        let after = if self.before_zeros.abs() > CUT_LEVEL {
            AFTER_CUT_SECS
        } else {
            AFTER_FADE_SECS
        };
        let wait = if self.holes.len() >= HOLES_PER_SEC || (self.heard && silent >= after) {
            RETRY_SECS
        } else if silent >= SILENT_RETRY_SECS {
            SILENT_RETRY_SECS
        } else {
            return false;
        };
        if self
            .last_try
            .is_some_and(|at| ((self.position - at) as f64) < wait * self.rate)
        {
            return false;
        }
        self.last_try = Some(self.position);
        self.heard = false;
        self.holes.clear();
        true
    }
}

/// What to do with one block of a stream.
#[derive(Debug, PartialEq)]
pub struct Accepted {
    /// Samples to append to the recording.
    pub samples: Vec<f32>,
    /// Sound may be lost: open a fresh stream.
    pub lost: bool,
}

/// Join the streams of one recording. Only one stream writes at a time.
pub struct Splice {
    rate: u32,
    writing: Option<u32>,
    /// A fresh stream that takes over with its first block.
    next: Option<u32>,
    /// Host time in samples at which the recording goes on.
    resume_at: Option<i64>,
    loss: LossDetector,
}

impl Splice {
    pub fn new(rate: u32, first_stream: u32) -> Self {
        Self {
            rate,
            writing: Some(first_stream),
            next: None,
            resume_at: None,
            loss: LossDetector::new(rate),
        }
    }

    /// Let this stream take over with its first block. `None` takes the permission back.
    pub fn expect(&mut self, stream: Option<u32>) {
        self.next = stream;
    }

    pub fn is_writing(&self, stream: u32) -> bool {
        self.writing == Some(stream)
    }

    /// Ignore every later block.
    pub fn close(&mut self) {
        self.writing = None;
        self.next = None;
    }

    /// Take a block that starts at `at` (host time in samples), or `None` if it is not needed.
    pub fn accept(
        &mut self,
        stream: u32,
        at: Option<i64>,
        mut samples: Vec<f32>,
    ) -> Option<Accepted> {
        let end = at.map(|at| at + samples.len() as i64);
        if self.next == Some(stream) {
            let shift = match (at, self.resume_at) {
                (Some(at), Some(resume_at)) => at - resume_at,
                _ => 0,
            };
            if shift.unsigned_abs() as f64 <= MAX_SHIFT_SECS * self.rate as f64 {
                if shift < 0 {
                    let overlap = shift.unsigned_abs() as usize;
                    if overlap >= samples.len() {
                        return None; // the other stream already delivered all of it
                    }
                    samples.drain(..overlap);
                } else {
                    samples.splice(..0, std::iter::repeat_n(0.0, shift as usize));
                }
            }
            self.writing = Some(stream);
            self.next = None;
        } else if !self.is_writing(stream) {
            return None;
        }
        self.resume_at = end;
        let lost = self.loss.push(&samples);
        Some(Accepted { samples, lost })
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

    /// The seconds at which the detector asked for a fresh stream.
    fn tries(parts: &[Vec<f32>]) -> Vec<f64> {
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
        assert_near(&tries(&[noise(20.0, 0.2)]), &[]);
        assert_near(
            &tries(&[word(4.0), silence(2.5), word(4.0), silence(2.5)]),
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
        assert_near(&tries(&[quiet]), &[]);
    }

    #[test]
    fn sound_cut_off_in_the_middle_asks_after_half_a_second() {
        assert_near(&tries(&[noise(5.0, 0.2), silence(4.0)]), &[5.5]);
    }

    #[test]
    fn sound_that_faded_asks_after_three_seconds() {
        assert_near(&tries(&[word(5.0), silence(4.0)]), &[8.0]);
    }

    #[test]
    fn chopped_sound_asks_within_a_second() {
        // Period and hole as measured on the CI Mac after a pause (samples at 48 kHz).
        for (period, hole) in [(512, 138), (512, 11), (512, 86), (1024, 512), (1536, 1151)] {
            let found = tries(&[noise(5.0, 0.2), chopped(3.0, period, hole)]);
            assert_eq!(found.len(), 1, "period {period}, hole {hole}: {found:?}");
            assert!(found[0] < 6.0, "period {period}, hole {hole}: {found:?}");
        }
    }

    #[test]
    fn it_does_not_ask_again_at_once() {
        // The fresh stream is chopped too, so the sound itself is.
        assert_near(&tries(&[chopped(25.0, 512, 138)]), &[0.1, 10.1, 20.1]);
    }

    #[test]
    fn a_long_silence_is_looked_at_every_half_minute() {
        assert_near(&tries(&[silence(70.0)]), &[30.0, 60.0]);
        assert_near(&tries(&[word(5.0), silence(65.0)]), &[8.0, 38.0, 68.0]);
    }

    fn block(value: f32) -> Vec<f32> {
        vec![value; BLOCK]
    }

    fn samples(accepted: Option<Accepted>) -> Vec<f32> {
        accepted.expect("the block was refused").samples
    }

    #[test]
    fn a_fresh_stream_takes_over_and_the_old_one_is_ignored() {
        let mut splice = Splice::new(RATE, 0);
        assert_eq!(samples(splice.accept(0, Some(0), block(0.1))), block(0.1));
        assert_eq!(
            splice.accept(1, Some(960), block(0.2)),
            None,
            "not expected yet"
        );
        splice.expect(Some(1));
        assert_eq!(samples(splice.accept(0, Some(960), block(0.1))), block(0.1));
        assert!(!splice.is_writing(1));
        assert_eq!(
            samples(splice.accept(1, Some(1920), block(0.2))),
            block(0.2)
        );
        assert!(splice.is_writing(1));
        assert_eq!(splice.accept(0, Some(1920), block(0.1)), None);
        assert_eq!(
            samples(splice.accept(1, Some(2880), block(0.2))),
            block(0.2)
        );
    }

    #[test]
    fn the_recording_keeps_its_length_where_two_streams_meet() {
        // A gap is filled.
        let mut splice = Splice::new(RATE, 0);
        splice.accept(0, Some(5_000), block(0.1));
        splice.expect(Some(1));
        let joined = samples(splice.accept(1, Some(6_000), block(0.2)));
        assert_eq!(joined, [vec![0.0; 40], block(0.2)].concat());

        // An overlap is dropped, also when it is longer than a block.
        let mut splice = Splice::new(RATE, 0);
        splice.accept(0, Some(5_000), block(0.1));
        splice.expect(Some(1));
        assert_eq!(splice.accept(1, Some(4_500), block(0.2)), None);
        assert!(splice.is_writing(0));
        let joined = samples(splice.accept(1, Some(5_460), block(0.2)));
        assert_eq!(joined.len(), BLOCK - 500);
    }

    #[test]
    fn times_that_cannot_be_compared_are_ignored() {
        for (first, second) in [
            (None, Some(10)),
            (Some(10), None),
            (Some(0), Some(9_000_000)),
        ] {
            let mut splice = Splice::new(RATE, 0);
            splice.accept(0, first, block(0.1));
            splice.expect(Some(1));
            assert_eq!(samples(splice.accept(1, second, block(0.2))), block(0.2));
        }
    }

    #[test]
    fn a_stream_that_is_given_up_never_takes_over() {
        let mut splice = Splice::new(RATE, 0);
        splice.expect(Some(1));
        splice.expect(None);
        assert_eq!(splice.accept(1, Some(0), block(0.2)), None);
        assert!(splice.accept(0, Some(0), block(0.1)).is_some());
        splice.expect(Some(2));
        splice.close();
        assert_eq!(splice.accept(0, Some(960), block(0.1)), None);
        assert_eq!(splice.accept(2, Some(960), block(0.1)), None);
    }
}
