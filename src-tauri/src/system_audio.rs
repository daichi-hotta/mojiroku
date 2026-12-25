//! Meeting system audio capture with ScreenCaptureKit (Phase 7, ADR-0017).
//!
//! One worker thread owns the running SCStream. Managed state holds the stop signal, buffer and
//! silence monitor. Keep OS dependencies in src-tauri.
//!
//! The running stream can lose the sound of an app for good (ADR-0078). The worker then opens a fresh
//! stream beside it and changes over when that one delivers.
//!
//! SCShareableContent::get checks TCC access (ADR-0017). Even after success, macOS 26.5 bugs or
//! Sequoia permission expiry can produce zero PCM
//!   while callbacks continue. Track peak RMS and the last audible block for silence warnings.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use screencapturekit::prelude::*;

use crate::audio::capture_loss::Splice;
use crate::audio::spool::{SharedPcm, WavSpoolWriter};

/// Use the same spool interval and tail as mic.rs.
const FLUSH_INTERVAL: Duration = Duration::from_secs(5);
const KEEP_TAIL_SECS: usize = 30;

/// Look for a stop request and for lost sound this often.
const TICK: Duration = Duration::from_millis(100);
/// Give up on a fresh stream that opened but delivered nothing for this long.
const FRESH_STREAM_TIMEOUT: Duration = Duration::from_secs(5);

/// SCK may return native 48 kHz stereo. Use the requested rate for WAV output because estimated
/// rates distorted pitch. Diagnose mismatches separately using frames and elapsed time.
const CAPTURE_SAMPLE_RATE: u32 = 48_000;
const CAPTURE_CHANNELS: i32 = 2;

/// Audible RMS threshold. The spike measured 0.36 for audio and zero for silence.
pub(crate) const SILENCE_RMS_THRESHOLD: f32 = 1e-4;

/// Decode little-endian f32 samples and ignore trailing partial bytes.
fn bytes_to_f32(bytes: &[u8]) -> Vec<f32> {
    let (words, _rest) = bytes.as_chunks::<4>();
    words.iter().map(|w| f32::from_le_bytes(*w)).collect()
}

/// Downmix AudioBufferList channel counts and f32 buffers to mono.
fn downmix_to_mono(bufs: &[(u32, Vec<f32>)]) -> Vec<f32> {
    if bufs.len() > 1 {
        // Planar mono buffers. Average frames up to the shortest buffer.
        let frames = bufs.iter().map(|(_, d)| d.len()).min().unwrap_or(0);
        (0..frames)
            .map(|i| bufs.iter().map(|(_, d)| d[i]).sum::<f32>() / bufs.len() as f32)
            .collect()
    } else if let Some((ch, data)) = bufs.first() {
        let ch = (*ch).max(1) as usize;
        if ch <= 1 {
            data.clone()
        } else {
            // Average channels per interleaved frame
            data.chunks_exact(ch)
                .map(|fr| fr.iter().sum::<f32>() / ch as f32)
                .collect()
        }
    } else {
        Vec::new()
    }
}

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
}

impl SilenceMonitor {
    fn new() -> Self {
        Self {
            any_callback: AtomicBool::new(false),
            peak_rms_micro: AtomicU64::new(0),
            last_nonsilent_ms: AtomicU64::new(0),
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

/// Active session. SCStream stays on the worker.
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

/// Check screen and system audio access with SCShareableContent::get before meetings and after
/// updates (ADR-0017). Monitor RMS separately to confirm audible capture.
pub fn check_permission() -> bool {
    match SCShareableContent::get() {
        Ok(_) => true,
        Err(e) => {
            eprintln!("[system_audio] 権限未許可または取得失敗: {e:?}");
            false
        }
    }
}

/// Where the audio callbacks of every stream of a recording deliver.
struct Sink {
    started: Instant,
    splice: Mutex<Splice>,
    samples: Arc<SharedPcm>,
    silence: Arc<SilenceMonitor>,
    /// Set by a callback when the sound may be lost.
    lost: AtomicBool,
}

impl Sink {
    fn deliver(&self, stream: u32, at: Option<i64>, mono: Vec<f32>) {
        {
            static SEEN: Mutex<Vec<(u32, usize, usize)>> = Mutex::new(Vec::new());
            let mut seen = SEEN.lock().unwrap();
            let i = seen.iter().position(|s| s.0 == stream).unwrap_or_else(|| {
                seen.push((stream, 0, 0));
                seen.len() - 1
            });
            seen[i].1 += mono.len();
            seen[i].2 += mono.iter().filter(|s| **s == 0.0).count();
            if seen[i].1 >= 48_000 {
                eprintln!(
                    "DIAGS {:.1} s stream {stream}: {}% zeros, at {at:?}",
                    self.started.elapsed().as_secs_f64(),
                    seen[i].2 * 100 / seen[i].1
                );
                seen[i].1 = 0;
                seen[i].2 = 0;
            }
        }
        // Hold the lock until the samples are appended, so two streams cannot swap their blocks.
        let Ok(mut splice) = self.splice.lock() else {
            return;
        };
        let Some(accepted) = splice.accept(stream, at, mono) else {
            return;
        };
        self.silence.record(
            rms(&accepted.samples),
            self.started.elapsed().as_millis() as u64,
        );
        self.samples.push(&accepted.samples);
        if accepted.lost {
            self.lost.store(true, Ordering::Relaxed);
        }
    }
}

fn diag_config(audio: bool) -> SCStreamConfiguration {
    SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_captures_audio(audio)
        .with_sample_rate(CAPTURE_SAMPLE_RATE as i32)
        .with_channel_count(CAPTURE_CHANNELS)
        .with_excludes_current_process_audio(true)
}

fn diag_remedy() -> String {
    std::env::var("DIAG_REMEDY").unwrap_or_default()
}

/// Open and start a stream that delivers to the sink under this number.
fn open_stream(sink: &Arc<Sink>, id: u32) -> Result<SCStream, String> {
    // Check TCC and fetch shareable content. The i18n dictionary supplies System Settings
    // instructions.
    let content =
        SCShareableContent::get().map_err(|e| format!("error.system_audio.permission: {e:?}"))?;
    let displays = content.displays();
    let display = displays.first().ok_or("error.system_audio.no_display")?;

    // Capture audio across the display without excluding windows.
    let filter = SCContentFilter::create()
        .with_display(display)
        .with_excluding_windows(&[])
        .build();

    let config = diag_config(true);

    let mut stream = SCStream::new(&filter, &config);

    // Register a no-op screen handler to match the tested configuration.
    stream.add_output_handler(
        |_sample: CMSampleBuffer, _of_type: SCStreamOutputType| {},
        SCStreamOutputType::Screen,
    );

    // Downmix audio to mono, append it and track RMS.
    let sink = Arc::clone(sink);
    stream.add_output_handler(
        move |sample: CMSampleBuffer, of_type: SCStreamOutputType| {
            if !matches!(of_type, SCStreamOutputType::Audio) {
                return;
            }
            let Some(list) = sample.audio_buffer_list() else {
                return;
            };
            let bufs: Vec<(u32, Vec<f32>)> = list
                .iter()
                .map(|b| (b.number_channels, bytes_to_f32(b.data())))
                .collect();
            let at = sample
                .presentation_timestamp()
                .as_seconds()
                .map(|secs| (secs * CAPTURE_SAMPLE_RATE as f64).round() as i64);
            sink.deliver(id, at, downmix_to_mono(&bufs));
        },
        SCStreamOutputType::Audio,
    );

    stream
        .start_capture()
        .map_err(|e| format!("システム音声キャプチャの開始に失敗: {e:?}"))?;
    Ok(stream)
}

/// Stop a stream that no longer writes. In the background, so that macOS cannot hold up the recording.
fn retire(stream: SCStream) {
    std::thread::spawn(move || {
        let _ = stream.stop_capture();
    });
}

/// A stream that is to take over from the running one (ADR-0078).
struct FreshStream {
    id: u32,
    asked: Instant,
    /// Opening takes a moment, so another thread does it and Stop never waits for it.
    opening: Receiver<Result<SCStream, String>>,
    stream: Option<SCStream>,
}

impl FreshStream {
    fn open(sink: &Arc<Sink>, id: u32) -> Self {
        sink.splice.lock().unwrap().expect(Some(id));
        let (tx, opening) = mpsc::channel();
        let sink = Arc::clone(sink);
        std::thread::spawn(move || {
            if diag_remedy() == "late" {
                std::thread::sleep(Duration::from_secs(2));
            }
            let _ = tx.send(open_stream(&sink, id));
        });
        Self {
            id,
            asked: Instant::now(),
            opening,
            stream: None,
        }
    }

    /// Look how far it is. Replaces `running` once this stream writes; `None` when nothing is left
    /// to wait for.
    fn advance(mut self, sink: &Sink, running: &mut SCStream) -> Option<Self> {
        if self.stream.is_none() {
            match self.opening.try_recv() {
                Ok(Ok(stream)) => self.stream = Some(stream),
                Err(TryRecvError::Empty) => return Some(self),
                failed => {
                    let reason = match failed {
                        Ok(Err(e)) => e,
                        _ => "its thread ended".into(),
                    };
                    eprintln!("system audio: stream {} did not open: {reason}", self.id);
                    sink.splice.lock().unwrap().expect(None);
                    return None;
                }
            }
        }
        let mut splice = sink.splice.lock().unwrap();
        if splice.is_writing(self.id) {
            let stream = self.stream.take()?;
            eprintln!(
                "system audio: no or broken sound, stream {} took over after {} ms",
                self.id,
                self.asked.elapsed().as_millis()
            );
            let old = std::mem::replace(running, stream);
            if diag_remedy() == "keepold" {
                std::mem::forget(old);
            } else {
                retire(old);
            }
            return None;
        }
        if self.asked.elapsed() < FRESH_STREAM_TIMEOUT {
            return Some(self);
        }
        splice.expect(None);
        eprintln!("system audio: stream {} delivered nothing", self.id);
        self.discard();
        None
    }

    /// Stop it, also when it is still being opened.
    fn discard(self) {
        std::thread::spawn(move || {
            let stream = self
                .stream
                .or_else(|| self.opening.recv().ok().and_then(Result::ok));
            if let Some(stream) = stream {
                let _ = stream.stop_capture();
            }
        });
    }
}

/// Start capture. Check permissions and set up the stream on the worker.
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
    let sink = Arc::new(Sink {
        started: Instant::now(),
        splice: Mutex::new(Splice::new(CAPTURE_SAMPLE_RATE, 0)),
        samples: Arc::clone(&samples),
        silence: Arc::clone(&silence),
        lost: AtomicBool::new(false),
    });

    let handle = std::thread::spawn(move || {
        let mut stream = match open_stream(&sink, 0) {
            Ok(stream) => stream,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        let _ = ready_tx.send(Ok(()));

        // Flush to the spool every FLUSH_INTERVAL, retaining KEEP_TAIL.
        let mut flushed = Instant::now();
        let mut fresh: Option<FreshStream> = None;
        let mut last_id = 0;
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
            let lost = sink.lost.swap(false, Ordering::Relaxed);
            let remedy = diag_remedy();
            if lost && ["stopfirst", "toggle", "restart", "none"].contains(&remedy.as_str()) {
                let t = Instant::now();
                match remedy.as_str() {
                    "stopfirst" => {
                        let r = stream.stop_capture();
                        last_id += 1;
                        sink.splice.lock().unwrap().expect(Some(last_id));
                        match open_stream(&sink, last_id) {
                            Ok(new) => stream = new,
                            Err(e) => eprintln!("DIAGS failed {e}"),
                        }
                        eprintln!("DIAGS stop {r:?}");
                    }
                    "toggle" => {
                        let r = stream.update_configuration(&diag_config(false));
                        let q = stream.update_configuration(&diag_config(true));
                        eprintln!("DIAGS toggle {r:?} {q:?}");
                    }
                    "restart" => {
                        let r = stream.stop_capture();
                        let q = stream.start_capture();
                        eprintln!("DIAGS restart {r:?} {q:?}");
                    }
                    _ => {}
                }
                eprintln!(
                    "DIAGS {:.1} s remedy {remedy} took {} ms",
                    sink.started.elapsed().as_secs_f64(),
                    t.elapsed().as_millis()
                );
                continue;
            }
            fresh = match fresh {
                Some(fresh) => fresh.advance(&sink, &mut stream),
                None if lost => {
                    last_id += 1;
                    Some(FreshStream::open(&sink, last_id))
                }
                None => None,
            };
        }
        let _ = stream.stop_capture(); // Stop synchronously before draining
        sink.splice.lock().unwrap().close();
        drop(stream);
        if let Some(fresh) = fresh {
            fresh.discard();
        }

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
    fn bytes_to_f32_reinterprets_le() {
        let bytes = 1.0_f32.to_le_bytes();
        assert_eq!(bytes_to_f32(&bytes), vec![1.0]);
        // Discard fewer than four trailing bytes.
        let mut v = 0.5_f32.to_le_bytes().to_vec();
        v.push(0xAB);
        assert_eq!(bytes_to_f32(&v), vec![0.5]);
    }

    #[test]
    fn downmix_interleaved_stereo() {
        // Average interleaved stereo frames.
        let data = vec![1.0, -1.0, 0.5, 0.5];
        let mono = downmix_to_mono(&[(2, data)]);
        assert_eq!(mono, vec![0.0, 0.5]);
    }

    #[test]
    fn downmix_planar_stereo() {
        // Average the two planar channels.
        let mono = downmix_to_mono(&[(1, vec![1.0, 1.0]), (1, vec![-1.0, 0.0])]);
        assert_eq!(mono, vec![0.0, 0.5]);
    }

    #[test]
    fn downmix_mono_passthrough() {
        let mono = downmix_to_mono(&[(1, vec![0.1, 0.2, 0.3])]);
        assert_eq!(mono, vec![0.1, 0.2, 0.3]);
    }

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
