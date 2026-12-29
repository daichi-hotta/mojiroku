//! Meeting system audio capture (Phase 7, ADR-0017): ScreenCaptureKit on macOS, WASAPI loopback on
//! Windows.
//!
//! The capture stays on one thread. Managed state holds the stop signal, buffer and silence monitor.
//! Keep OS dependencies in src-tauri.

#[cfg(windows)]
mod loopback;
#[cfg(target_os = "macos")]
mod screen_capture;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::audio::spool::{SharedPcm, WavSpoolWriter};
#[cfg(windows)]
pub use loopback::check_permission;
#[cfg(windows)]
use loopback::Capture;
#[cfg(target_os = "macos")]
pub use screen_capture::check_permission;
#[cfg(target_os = "macos")]
use screen_capture::Capture;

/// Use the same spool interval and tail as mic.rs.
const FLUSH_INTERVAL: Duration = Duration::from_secs(5);
const KEEP_TAIL_SECS: usize = 30;

/// Look for a stop request and for lost sound this often.
const TICK: Duration = Duration::from_millis(100);
/// The rate of the recording on every system.
const CAPTURE_SAMPLE_RATE: u32 = 48_000;

/// Audible RMS threshold. The spike measured 0.36 for audio and zero for silence.
pub(crate) const SILENCE_RMS_THRESHOLD: f32 = 1e-4;

/// Mono root mean square for silence detection.
pub(crate) fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        0.0
    } else {
        (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
    }
}

/// Downmix interleaved f32 PCM for playback.
pub fn interleaved_to_mono(samples: &[f32], channels: u16) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    if ch <= 1 {
        return samples.to_vec();
    }
    samples
        .chunks_exact(ch)
        .map(|fr| fr.iter().sum::<f32>() / ch as f32)
        .collect()
}

/// Use linear interpolation only to align playback tracks.
pub fn resample_linear_mono(input: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if input.is_empty() || from_rate == 0 || to_rate == 0 || from_rate == to_rate {
        return input.to_vec();
    }
    let ratio = to_rate as f64 / from_rate as f64;
    let out_len = ((input.len() as f64) * ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src = i as f64 / ratio;
        let i0 = src.floor() as usize;
        let frac = (src - i0 as f64) as f32;
        let s0 = input.get(i0).copied().unwrap_or(0.0);
        let s1 = input.get(i0 + 1).copied().unwrap_or(s0);
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

/// Sum equal-rate mono tracks to the longer length and clamp. The reference for the playback mix.
#[cfg(test)]
pub fn mix_mono(a: &[f32], b: &[f32]) -> Vec<f32> {
    let n = a.len().max(b.len());
    (0..n)
        .map(|i| {
            let s = a.get(i).copied().unwrap_or(0.0) + b.get(i).copied().unwrap_or(0.0);
            s.clamp(-1.0, 1.0)
        })
        .collect()
}

/// Convert owned PCM to mono at the playback rate.
pub fn to_playback_mono(
    samples: Vec<f32>,
    channels: u16,
    from_rate: u32,
    to_rate: u32,
) -> Vec<f32> {
    // Reuse mono input and allocate only for multichannel data.
    let mono = if channels <= 1 {
        samples
    } else {
        interleaved_to_mono(&samples, channels)
    };
    // Reuse the buffer when rates match.
    if from_rate == to_rate {
        mono
    } else {
        resample_linear_mono(&mono, from_rate, to_rate)
    }
}

/// Lock-free silence statistics updated by the audio callback.
pub struct SilenceMonitor {
    /// Whether any audio callback fired.
    any_callback: AtomicBool,
    /// Store peak RMS scaled by one million as an atomic integer.
    peak_rms_micro: AtomicU64,
    /// Elapsed ms at last audible block, zero if none.
    last_nonsilent_ms: AtomicU64,
    /// The sound of the computer is not recorded at the moment, or not that of the main device.
    /// Only Windows records each device on its own.
    output_lost: AtomicBool,
}

impl SilenceMonitor {
    fn new() -> Self {
        Self {
            any_callback: AtomicBool::new(false),
            peak_rms_micro: AtomicU64::new(0),
            last_nonsilent_ms: AtomicU64::new(0),
            output_lost: AtomicBool::new(false),
        }
    }

    /// Record RMS and elapsed time for one callback block.
    fn record(&self, rms: f32, elapsed_ms: u64) {
        self.any_callback.store(true, Ordering::Relaxed);
        let micro = (rms.max(0.0) * 1e6) as u64;
        self.peak_rms_micro.fetch_max(micro, Ordering::Relaxed);
        if rms > SILENCE_RMS_THRESHOLD {
            self.last_nonsilent_ms.store(elapsed_ms, Ordering::Relaxed);
        }
    }

    /// Peak observed RMS.
    pub fn peak_rms(&self) -> f32 {
        self.peak_rms_micro.load(Ordering::Relaxed) as f32 / 1e6
    }

    /// Whether a callback fired.
    pub fn any_callback(&self) -> bool {
        self.any_callback.load(Ordering::Relaxed)
    }

    /// Elapsed ms at last audible block for silence warnings, zero if none.
    // A watchdog can compare elapsed time with the last audible block.
    #[allow(dead_code)]
    pub fn last_nonsilent_ms(&self) -> u64 {
        self.last_nonsilent_ms.load(Ordering::Relaxed)
    }
}

/// Where the callbacks of the capture put the sound, as mono at CAPTURE_SAMPLE_RATE.
struct Sink {
    samples: Arc<SharedPcm>,
    silence: Arc<SilenceMonitor>,
    began: Instant,
}

impl Sink {
    #[cfg(not(windows))]
    fn take(&self, mono: &[f32]) {
        let elapsed = self.began.elapsed().as_millis() as u64;
        // What a pause leaves out does not count as sound of the recording either.
        let level = if self.samples.is_paused() {
            0.0
        } else {
            rms(mono)
        };
        self.silence.record(level, elapsed);
        self.samples.push(mono);
    }

    /// For sound that waited since it came (`SharedPcm::push_waited`).
    #[cfg(windows)]
    fn take_waited(&self, mono: &[f32]) {
        let elapsed = self.began.elapsed().as_millis() as u64;
        self.silence.record(rms(mono), elapsed);
        self.samples.push_waited(mono);
    }
}

/// Active session. The capture stays on the worker.
pub struct CaptureSession {
    stop_tx: Sender<()>,
    samples: Arc<SharedPcm>,
    /// Worker result after finalizing the spool.
    result_rx: Receiver<Result<(PathBuf, u64), String>>,
    handle: JoinHandle<()>,
    sample_rate: u32,
    silence: Arc<SilenceMonitor>,
    /// Flush error indicating dropped chunks.
    spool_error: Arc<Mutex<Option<String>>>,
}

/// Stop result. Audio stays in the spool WAV.
pub struct SystemStopInfo {
    pub spool_path: PathBuf,
    /// Mono samples written, zero for no recording.
    pub samples_written: u64,
    pub sample_rate: u32,
    pub peak_rms: f32,
    /// Whether callbacks fired, for silence warnings.
    #[allow(dead_code)]
    pub any_callback: bool,
    /// Flush warning for partial audio. None means complete.
    pub spool_error: Option<String>,
    /// When the first audio callback delivered samples (Issue #65 start-offset measurement).
    /// `None` if the stream never delivered anything.
    pub first_sample_at: Option<std::time::Instant>,
}

/// Manage one capture session at a time.
pub struct SystemAudioState(pub Mutex<Option<CaptureSession>>);

impl SystemAudioState {
    pub fn new() -> Self {
        Self(Mutex::new(None))
    }
}

/// Start capture. Check permissions and set up the capture on the worker.
pub fn start(state: &SystemAudioState, spool_path: PathBuf) -> Result<(), String> {
    let mut guard = state.0.lock().unwrap();
    if guard.is_some() {
        return Err("error.system_audio.busy".into());
    }

    let mut spool = WavSpoolWriter::create(&spool_path, CAPTURE_SAMPLE_RATE, 1)
        .map_err(|e| format!("spool create: {e}"))?;

    let samples = Arc::new(SharedPcm::new());
    let silence = Arc::new(SilenceMonitor::new());
    let spool_error = Arc::new(Mutex::new(None));
    let spool_error_w = Arc::clone(&spool_error);
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    // Report initialization success or failure to the caller.
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let (result_tx, result_rx) = mpsc::channel::<Result<(PathBuf, u64), String>>();
    const KEEP_TAIL: usize = KEEP_TAIL_SECS * CAPTURE_SAMPLE_RATE as usize; // mono

    let shared = Arc::clone(&samples);
    let sink = Sink {
        samples: Arc::clone(&samples),
        silence: Arc::clone(&silence),
        began: Instant::now(),
    };

    let handle = std::thread::spawn(move || {
        let mut capture = match Capture::open(sink) {
            Ok(capture) => capture,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        let _ = ready_tx.send(Ok(()));

        // Flush to the spool every FLUSH_INTERVAL, retaining KEEP_TAIL.
        let mut flushed = Instant::now();
        loop {
            match stop_rx.recv_timeout(TICK) {
                Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if flushed.elapsed() >= FLUSH_INTERVAL {
                flushed = Instant::now();
                let chunk = shared.take_flush_chunk(KEEP_TAIL);
                if !chunk.is_empty() {
                    if let Err(e) = spool.append(&chunk).and_then(|_| spool.flush()) {
                        *spool_error_w.lock().unwrap() = Some(e);
                    }
                }
            }
            capture.look();
        }
        capture.close(); // Stop synchronously before draining

        // Drain the remaining samples and finalize.
        let rest = shared.take_flush_chunk(0);
        if !rest.is_empty() {
            if let Err(e) = spool.append(&rest) {
                *spool_error_w.lock().unwrap() = Some(e);
            }
        }
        let _ = result_tx.send(spool.finalize());
    });

    match ready_rx.recv() {
        Ok(Ok(())) => {
            *guard = Some(CaptureSession {
                stop_tx,
                samples,
                result_rx,
                handle,
                sample_rate: CAPTURE_SAMPLE_RATE,
                silence,
                spool_error,
            });
            Ok(())
        }
        Ok(Err(e)) => {
            let _ = handle.join();
            let _ = std::fs::remove_file(&spool_path); // Remove empty spools
            Err(e)
        }
        Err(_) => {
            let _ = handle.join();
            let _ = std::fs::remove_file(&spool_path);
            Err("キャプチャスレッドの初期化に失敗しました".into())
        }
    }
}

/// Share the active mono buffer and rate with live transcription.
pub fn live_handle(state: &SystemAudioState) -> Option<(Arc<SharedPcm>, u32)> {
    let guard = state.0.lock().unwrap();
    guard
        .as_ref()
        .map(|s| (Arc::clone(&s.samples), s.sample_rate))
}

/// Whether the running capture misses sound that the user expects in it.
pub fn output_lost(state: &SystemAudioState) -> bool {
    let guard = state.0.lock().unwrap();
    guard
        .as_ref()
        .is_some_and(|s| s.silence.output_lost.load(Ordering::Relaxed))
}

/// Stop and finalize the WAV, returning the path, sample count and rate.
pub fn stop(state: &SystemAudioState) -> Result<SystemStopInfo, String> {
    let session = state
        .0
        .lock()
        .unwrap()
        .take()
        .ok_or("システム音声をキャプチャしていません")?;
    let CaptureSession {
        stop_tx,
        samples,
        result_rx,
        handle,
        sample_rate,
        silence,
        spool_error,
    } = session;
    let _ = stop_tx.send(());
    let _ = handle.join();
    let (spool_path, samples_written) = result_rx
        .recv()
        .map_err(|_| "キャプチャワーカーが結果を返しませんでした".to_string())??;
    let spool_error = spool_error.lock().unwrap().take();
    Ok(SystemStopInfo {
        spool_path,
        samples_written,
        sample_rate,
        peak_rms: silence.peak_rms(),
        any_callback: silence.any_callback(),
        spool_error,
        first_sample_at: samples.first_push_at(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rms_silence_vs_signal() {
        assert_eq!(rms(&[]), 0.0);
        assert_eq!(rms(&[0.0, 0.0, 0.0]), 0.0);
        assert!((rms(&[1.0, -1.0, 1.0, -1.0]) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn silence_monitor_tracks_peak_and_nonsilent() {
        let m = SilenceMonitor::new();
        assert!(!m.any_callback());
        assert_eq!(m.peak_rms(), 0.0);
        assert_eq!(m.last_nonsilent_ms(), 0);

        m.record(0.0, 1000); // Zeros mark callback activity without updating last_nonsilent.
        assert!(m.any_callback());
        assert_eq!(m.last_nonsilent_ms(), 0);

        m.record(0.36, 2000); // Audible input
        assert!((m.peak_rms() - 0.36).abs() < 1e-3);
        assert_eq!(m.last_nonsilent_ms(), 2000);

        m.record(0.0, 3000); // Silence preserves peak and last_nonsilent.
        assert!((m.peak_rms() - 0.36).abs() < 1e-3);
        assert_eq!(m.last_nonsilent_ms(), 2000);
    }

    #[test]
    fn interleaved_to_mono_averages_channels() {
        // Average stereo frames
        assert_eq!(
            interleaved_to_mono(&[1.0, -1.0, 0.5, 0.5], 2),
            vec![0.0, 0.5]
        );
        // Mono passes through
        assert_eq!(interleaved_to_mono(&[0.1, 0.2], 1), vec![0.1, 0.2]);
    }

    #[test]
    fn resample_linear_mono_basics() {
        // Equal rates preserve samples.
        assert_eq!(
            resample_linear_mono(&[0.1, 0.2, 0.3], 48_000, 48_000),
            vec![0.1, 0.2, 0.3]
        );
        // Doubling the rate roughly doubles length.
        let up = resample_linear_mono(&[0.0, 1.0], 1, 2);
        assert_eq!(up.len(), 4);
        assert_eq!(up[0], 0.0); // Start at the origin
                                // Halving the rate roughly halves length.
        assert_eq!(resample_linear_mono(&[0.0, 1.0, 0.0, 1.0], 2, 1).len(), 2);
        // Empty stays empty.
        assert!(resample_linear_mono(&[], 48_000, 16_000).is_empty());
    }

    #[test]
    fn mix_mono_sums_and_clamps() {
        // Sum and clamp to the longer length.
        assert_eq!(
            mix_mono(&[0.5, 0.5], &[0.5, -0.5, 0.2]),
            vec![1.0, 0.0, 0.2]
        );
        // An empty track leaves the other unchanged.
        assert_eq!(mix_mono(&[0.3, 0.4], &[]), vec![0.3, 0.4]);
    }

    #[test]
    fn to_playback_mono_passthrough_and_transform() {
        // Matching mono input passes through without copying.
        assert_eq!(
            to_playback_mono(vec![0.1, 0.2, 0.3], 1, 48_000, 48_000),
            vec![0.1, 0.2, 0.3]
        );
        // Average stereo without resampling.
        assert_eq!(
            to_playback_mono(vec![1.0, -1.0, 0.5, 0.5], 2, 48_000, 48_000),
            vec![0.0, 0.5]
        );
        // A different rate changes mono length.
        assert_eq!(to_playback_mono(vec![0.0, 1.0], 1, 1, 2).len(), 4);
    }
}
