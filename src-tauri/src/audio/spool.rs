//! Stream captured PCM to disk (ADR-0023).
//!
//! Avoid holding entire recordings in RAM.
//!
//! Callbacks only push samples. The worker drains chunks to the WAV and flushes. Live transcription
//! reads snapshots by absolute index across flushes.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Clamp f32 to the range from -1 to 1 and quantize to i16.
pub fn quantize_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

/// Convert i16 back to normalized f32.
pub fn dequantize_i16(v: i16) -> f32 {
    v as f32 / i16::MAX as f32
}

/// Shared capture buffer with absolute sample indices.
pub struct SharedPcm {
    inner: Mutex<PcmInner>,
    /// Wall-clock instant of the first non-empty push, i.e. the first audio callback that
    /// delivered samples. Used to measure the start offset between the mic and system
    /// tracks of a meeting recording (Issue #65). Not sample-exact: it carries about one
    /// buffer of delivery latency.
    first_push_at: std::sync::OnceLock<std::time::Instant>,
    /// Peak absolute amplitude since take_peak.
    peak_bits: AtomicU32,
    /// Odd while paused, one more for every change.
    pauses: AtomicU32,
}

struct PcmInner {
    /// Absolute index of `data[0]` after flushing.
    base: u64,
    data: Vec<f32>,
}

impl SharedPcm {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(PcmInner {
                base: 0,
                data: Vec::new(),
            }),
            first_push_at: std::sync::OnceLock::new(),
            peak_bits: AtomicU32::new(0),
            pauses: AtomicU32::new(0),
        }
    }

    /// While paused, silence takes the place of the sound, so nothing of it reaches the disk or the
    /// live captions, and the times of both tracks stay right (ADR-0091).
    pub fn set_paused(&self, paused: bool) {
        // Not in the middle of a push.
        let _pcm = self.inner.lock();
        if paused != self.is_paused() {
            self.pauses.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.pause_number() % 2 == 1
    }

    /// Another number for each pause.
    pub fn pause_number(&self) -> u32 {
        self.pauses.load(Ordering::Relaxed)
    }

    /// Return and reset the peak since the last call.
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak_bits.swap(0, Ordering::Relaxed))
    }

    /// Append from the audio callback without I/O.
    pub fn push(&self, samples: &[f32]) {
        self.append(samples, true);
    }

    /// For sound that waited since it came, and was silenced then if it came in a pause.
    #[cfg(any(windows, test))]
    pub fn push_waited(&self, samples: &[f32]) {
        self.append(samples, false);
    }

    fn append(&self, samples: &[f32], silence_a_pause: bool) {
        if samples.is_empty() {
            return;
        }
        let _ = self.first_push_at.set(std::time::Instant::now());
        let Ok(mut g) = self.inner.lock() else { return };
        if silence_a_pause && self.is_paused() {
            let len = g.data.len() + samples.len();
            g.data.resize(len, 0.0);
            return;
        }
        g.data.extend_from_slice(samples);
        drop(g);
        let peak = samples.iter().fold(0f32, |m, &x| m.max(x.abs())).min(1.0);
        if peak.is_finite() {
            self.peak_bits.fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
    }

    /// When the first audio callback delivered samples; `None` if none ever did.
    pub fn first_push_at(&self) -> Option<std::time::Instant> {
        self.first_push_at.get().copied()
    }

    /// Drain all but keep_tail samples.
    pub fn take_flush_chunk(&self, keep_tail: usize) -> Vec<f32> {
        let mut g = self.inner.lock().unwrap();
        if g.data.len() <= keep_tail {
            return Vec::new();
        }
        let n = g.data.len() - keep_tail;
        let out: Vec<f32> = g.data.drain(..n).collect();
        g.base += n as u64;
        out
    }

    /// Drop what was recorded before this absolute index.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))] // only dictation uses it
    pub fn forget_before(&self, index: u64) {
        let mut g = self.inner.lock().unwrap();
        let count = (index.saturating_sub(g.base) as usize).min(g.data.len());
        g.data.drain(..count);
        g.base += count as u64;
    }

    /// How many samples came so far.
    pub fn len_so_far(&self) -> u64 {
        let g = self.inner.lock().unwrap();
        g.base + g.data.len() as u64
    }

    /// Read from absolute index from_abs.
    pub fn snapshot_from(&self, from_abs: u64) -> (u64, Vec<f32>, bool) {
        let g = self.inner.lock().unwrap();
        let skipped = from_abs < g.base;
        let start = from_abs.max(g.base) - g.base;
        let start = (start as usize).min(g.data.len());
        let out = g.data[start..].to_vec();
        (g.base + g.data.len() as u64, out, skipped)
    }
}

impl Default for SharedPcm {
    fn default() -> Self {
        Self::new()
    }
}

/// WAV data and RIFF sizes use 32-bit lengths.
const MAX_WAV_SAMPLES: u64 = (u32::MAX as u64 - 64) / 2;

/// Check whether adding samples would exceed the WAV limit.
fn exceeds_wav_limit(already: u64, adding: usize) -> bool {
    already + adding as u64 > MAX_WAV_SAMPLES
}

/// Append-only 16-bit hound WAV writer.
///
/// Flush updates the RIFF and data lengths in the header.
///
/// The u32 size limit allows about 12.4 hours of mono or 6.2 hours of stereo at 48 kHz. Reject
/// longer writes.
pub struct WavSpoolWriter {
    writer: hound::WavWriter<BufWriter<File>>,
    path: PathBuf,
    /// Total interleaved samples written.
    samples_written: u64,
}

impl WavSpoolWriter {
    pub fn create(path: &Path, sample_rate: u32, channels: u16) -> Result<Self, String> {
        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let writer = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
        Ok(Self {
            writer,
            path: path.to_path_buf(),
            samples_written: 0,
        })
    }

    pub fn append(&mut self, samples: &[f32]) -> Result<(), String> {
        // Reject the entire append before exceeding the WAV size limit.
        if exceeds_wav_limit(self.samples_written, samples.len()) {
            return Err(format!(
                "spool: WAV data length limit ({MAX_WAV_SAMPLES} samples) exceeded"
            ));
        }
        for &s in samples {
            self.writer
                .write_sample(quantize_i16(s))
                .map_err(|e| e.to_string())?;
        }
        self.samples_written += samples.len() as u64;
        Ok(())
    }

    /// Update header lengths and flush to the OS for crash recovery.
    pub fn flush(&mut self) -> Result<(), String> {
        self.writer.flush().map_err(|e| e.to_string())
    }

    /// Finalize and return the path and sample count.
    pub fn finalize(self) -> Result<(PathBuf, u64), String> {
        let n = self.samples_written;
        self.writer.finalize().map_err(|e| e.to_string())?;
        Ok((self.path, n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_is_the_loudest_sample_since_the_last_read() {
        let pcm = SharedPcm::new();
        assert_eq!(pcm.take_peak(), 0.0);
        pcm.push(&[0.1, -0.4, 0.2]);
        pcm.push(&[0.3]);
        assert_eq!(pcm.take_peak(), 0.4, "negative samples count by magnitude");
        assert_eq!(pcm.take_peak(), 0.0, "reading resets it");
        pcm.push(&[2.0]);
        assert_eq!(pcm.take_peak(), 1.0, "clipped to full scale");
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mojiroku-spool-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_pause_keeps_the_time_and_not_the_sound() {
        let p = SharedPcm::new();
        p.push(&[0.1, 0.2]);
        p.set_paused(true);
        p.take_peak();
        p.push(&[0.9, 0.9, 0.9]);
        assert_eq!(p.take_peak(), 0.0);
        p.push_waited(&[0.4]);
        p.set_paused(false);
        p.push(&[0.3]);
        assert_eq!(p.take_flush_chunk(0), [0.1, 0.2, 0.0, 0.0, 0.0, 0.4, 0.3]);
    }

    #[test]
    fn shared_pcm_flush_keeps_tail_and_advances_base() {
        let p = SharedPcm::new();
        p.push(&[0.1; 100]);
        // Keep 30 and drain the first 70
        assert_eq!(p.take_flush_chunk(30).len(), 70);
        assert_eq!(p.len_so_far(), 100);
        // No excess when 30 remain.
        assert!(p.take_flush_chunk(30).is_empty());
        // Drain everything with keep_tail=0.
        assert_eq!(p.take_flush_chunk(0).len(), 30);
        let (consumed, rest, skipped) = p.snapshot_from(100);
        assert_eq!((consumed, rest.len(), skipped), (100, 0, false));
    }

    #[test]
    fn shared_pcm_forgets_what_was_read() {
        let p = SharedPcm::new();
        p.push(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        p.forget_before(3);
        assert_eq!(p.snapshot_from(3), (5, vec![4.0, 5.0], false));
        // Once more, and further than the recording goes.
        p.forget_before(3);
        p.forget_before(9);
        p.push(&[6.0]);
        assert_eq!(p.snapshot_from(5), (6, vec![6.0], false));
    }

    #[test]
    fn shared_pcm_snapshot_semantics() {
        let p = SharedPcm::new();
        p.push(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        // Read from the middle.
        let (c, s, skipped) = p.snapshot_from(2);
        assert_eq!((c, s, skipped), (5, vec![3.0, 4.0, 5.0], false));
        // Flushing three samples advances base to 3.
        assert_eq!(p.take_flush_chunk(2), vec![1.0, 2.0, 3.0]);
        // Index 2 fell behind base 3
        let (c, s, skipped) = p.snapshot_from(2);
        assert_eq!((c, s, skipped), (5, vec![4.0, 5.0], true));
        // Reading at base skips nothing.
        let (_, s, skipped) = p.snapshot_from(3);
        assert_eq!((s, skipped), (vec![4.0, 5.0], false));
        // At or beyond the end, return empty without skipping.
        let (c, s, skipped) = p.snapshot_from(5);
        assert_eq!((c, s.len(), skipped), (5, 0, false));
    }

    #[test]
    fn spool_writer_split_append_matches_oneshot() {
        // Chunked writes match the original single write.
        let samples = [0.0f32, 1.0, -1.0, 2.0, -2.0, 0.5, -0.25, 0.125];
        let a = tmp("split.wav");
        let b = tmp("oneshot.wav");

        let mut w = WavSpoolWriter::create(&a, 16_000, 1).unwrap();
        w.append(&samples[..3]).unwrap();
        w.flush().unwrap();
        w.append(&samples[3..]).unwrap();
        let (path, n) = w.finalize().unwrap();
        assert_eq!((path.as_path(), n), (a.as_path(), samples.len() as u64));

        crate::commands::write_wav(&b, &samples, 16_000, 1).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn spool_flush_leaves_readable_wav() {
        // A flushed header is readable before finalization.
        let a = tmp("crash.wav");
        let copied = tmp("crash-copy.wav");
        let mut w = WavSpoolWriter::create(&a, 48_000, 1).unwrap();
        w.append(&[0.5; 480]).unwrap();
        w.flush().unwrap();
        std::fs::copy(&a, &copied).unwrap();

        let mut r = hound::WavReader::open(&copied).unwrap();
        assert_eq!(r.spec().sample_rate, 48_000);
        assert_eq!(r.samples::<i16>().count(), 480);

        drop(w); // Drop only attempts finalization.
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&copied);
    }

    #[test]
    fn wav_limit_guard_boundary() {
        // Accept the exact limit and reject even one extra sample.
        //    Test the same boundary check used by append.
        assert!(!exceeds_wav_limit(MAX_WAV_SAMPLES, 0)); // Exactly at the limit
        assert!(!exceeds_wav_limit(MAX_WAV_SAMPLES - 1, 1)); // Reach the limit exactly
        assert!(exceeds_wav_limit(MAX_WAV_SAMPLES, 1)); // One over
        assert!(exceeds_wav_limit(MAX_WAV_SAMPLES - 1, 2)); // One sample over the limit.
        assert!(!exceeds_wav_limit(0, 48_000 * 60 * 60)); // An hour of mono at 48 kHz fits easily
    }
}
