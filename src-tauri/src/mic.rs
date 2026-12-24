//! Capture microphone audio with cpal. Stream is not Send, so keep it on a dedicated thread and
//! share only the stop signal and buffer. Keep CoreAudio dependencies in src-tauri.
//!
//! Stream PCM to disk instead of keeping the full recording in RAM (ADR-0023).

use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use block2::RcBlock;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio::{
    kAudioDevicePropertyTransportType, kAudioDeviceTransportTypeBluetooth,
    kAudioDeviceTransportTypeBluetoothLE, kAudioHardwarePropertyDefaultInputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertySelector,
};

use crate::audio::spool::{SharedPcm, WavSpoolWriter};

/// Flush interval bounds potential loss on a crash.
const FLUSH_INTERVAL: Duration = Duration::from_secs(5);
/// Retain enough seconds for the 14 s live tail, a tick and slow Whisper inference.
const KEEP_TAIL_SECS: usize = 30;

/// Active session. Stream stays on the worker.
pub struct RecordingSession {
    stop_tx: Sender<()>,
    samples: Arc<SharedPcm>,
    /// Worker returns the path and sample count after finalization.
    result_rx: Receiver<Result<(PathBuf, u64), String>>,
    handle: JoinHandle<()>,
    sample_rate: u32,
    channels: u16,
    /// Flush I/O errors such as a full disk.
    spool_error: Arc<Mutex<Option<String>>>,
}

/// Manage one recording session at a time.
pub struct MicState(pub Mutex<Option<RecordingSession>>);

impl MicState {
    pub fn new() -> Self {
        Self(Mutex::new(None))
    }
}

/// Stop result. PCM stays in the temporary WAV.
pub struct MicStopInfo {
    pub spool_path: PathBuf,
    /// Interleaved samples written, zero if empty.
    pub samples_written: u64,
    pub sample_rate: u32,
    pub channels: u16,
    /// Flush warning for partial saves. None means complete.
    pub spool_error: Option<String>,
    /// When the first audio callback delivered samples (Issue #65 start-offset measurement).
    /// `None` if the stream never delivered anything.
    pub first_sample_at: Option<std::time::Instant>,
}

fn normalize_i16(s: i16) -> f32 {
    s as f32 / 32768.0
}

fn normalize_u16(s: u16) -> f32 {
    (s as f32 - 32768.0) / 32768.0
}

/// Build a stream that pushes the device's samples to `samples` as f32.
fn input_stream(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    format: SampleFormat,
    samples: Arc<SharedPcm>,
) -> Result<cpal::Stream, String> {
    let on_error = |err| eprintln!("cpal stream error: {err}");
    match format {
        SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _: &_| samples.push(data),
            on_error,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], _: &_| {
                let f: Vec<f32> = data.iter().map(|&s| normalize_i16(s)).collect();
                samples.push(&f);
            },
            on_error,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            config,
            move |data: &[u16], _: &_| {
                let f: Vec<f32> = data.iter().map(|&s| normalize_u16(s)).collect();
                samples.push(&f);
            },
            on_error,
            None,
        ),
        other => return Err(format!("未対応のサンプル形式: {other:?}")),
    }
    .map_err(|e| e.to_string())
}

/// Whether macOS lets mojiroku use the microphone. Without the permission a recording is silent and
/// no error says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Allowed,
    NotAskedYet,
    Denied,
}

pub fn access() -> Access {
    // SAFETY: a constant of AVFoundation, which every supported macOS has.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Access::Allowed;
    };
    // SAFETY: `audio` is a valid media type.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
        AVAuthorizationStatus::NotDetermined => Access::NotAskedYet,
        AVAuthorizationStatus::Denied | AVAuthorizationStatus::Restricted => Access::Denied,
        _ => Access::Allowed,
    }
}

/// Shows the macOS dialog for the microphone, if the user has not answered it yet.
pub fn ask_for_access() {
    // SAFETY: as in `access`. The block takes the answer and does nothing with it.
    unsafe {
        if let Some(audio) = AVMediaTypeAudio {
            let answered = RcBlock::new(|_| {});
            AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &answered);
        }
    }
}

/// Whether the default microphone is part of Bluetooth headphones. They play music in a lower quality
/// while it is open.
pub fn is_bluetooth() -> bool {
    let system = kAudioObjectSystemObject as AudioObjectID;
    number(system, kAudioHardwarePropertyDefaultInputDevice)
        .and_then(|device| number(device, kAudioDevicePropertyTransportType))
        .is_some_and(|kind| {
            [
                kAudioDeviceTransportTypeBluetooth,
                kAudioDeviceTransportTypeBluetoothLE,
            ]
            .contains(&kind)
        })
}

/// A property of CoreAudio that is one number.
fn number(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Option<u32> {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut number = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the pointers are valid during the call, and `size` is the room behind the last one.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            std::ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut number).cast(),
        )
    };
    (status == 0).then_some(number)
}

/// The default microphone, recording into memory only until it is dropped (dictation, ADR-0065).
/// Not `Send`: keep it on the thread that opened it.
pub struct MemoryRecording {
    stream: cpal::Stream,
    samples: Arc<SharedPcm>,
    sample_rate: u32,
    channels: u16,
}

impl MemoryRecording {
    pub fn start() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("error.mic.no_input_device")?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("error.mic.input_config: {e}"))?;
        let (sample_rate, channels) = (supported.sample_rate(), supported.channels());
        let samples = Arc::new(SharedPcm::new());
        let format = supported.sample_format();
        let stream = input_stream(&device, supported.into(), format, Arc::clone(&samples))?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            stream,
            samples,
            sample_rate,
            channels,
        })
    }

    /// Whether anything but silence came from the microphone. The first moment after the start is empty.
    pub fn hears(&self) -> bool {
        self.samples.take_peak() > 0.0
    }

    /// Reads the audio while the recording goes on.
    pub fn reader(&self) -> MemoryReader {
        MemoryReader {
            samples: Arc::clone(&self.samples),
            sample_rate: self.sample_rate,
            channels: self.channels,
        }
    }

    /// Stop and return the audio as mono at `rate`.
    pub fn finish(self, rate: u32) -> Vec<f32> {
        drop(self.stream); // Stop CoreAudio synchronously before draining.
        let samples = self.samples.take_flush_chunk(0);
        crate::system_audio::to_playback_mono(samples, self.channels, self.sample_rate, rate)
    }
}

/// The audio of a [`MemoryRecording`] that still goes on.
pub struct MemoryReader {
    samples: Arc<SharedPcm>,
    sample_rate: u32,
    channels: u16,
}

impl MemoryReader {
    /// The sound of the last moment as mono, and its sample rate.
    pub fn latest(&self, time: std::time::Duration) -> (Vec<f32>, u32) {
        let count = (time.as_secs_f64() * f64::from(self.sample_rate)) as u64;
        let (end, _, _) = self.samples.snapshot_from(u64::MAX);
        let start = end.saturating_sub(count * u64::from(self.channels));
        let (_, samples, _) = self.samples.snapshot_from(start);
        let (channels, rate) = (self.channels, self.sample_rate);
        (
            crate::system_audio::to_playback_mono(samples, channels, rate, rate),
            rate,
        )
    }

    /// What was recorded so far as mono at `rate`, without the first `heard` samples at that rate.
    pub fn read_from(&self, heard: usize, rate: u32) -> Vec<f32> {
        let frame = heard as u64 * u64::from(self.sample_rate) / u64::from(rate);
        let (_, samples, _) = self.samples.snapshot_from(frame * u64::from(self.channels));
        crate::system_audio::to_playback_mono(samples, self.channels, self.sample_rate, rate)
    }
}

/// Start a stream on the default input device.
pub fn start(state: &MicState, spool_path: PathBuf) -> Result<(), String> {
    let mut guard = state.0.lock().unwrap();
    if guard.is_some() {
        return Err("error.mic.busy".into());
    }

    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("error.mic.no_input_device")?;
    let supported = device
        .default_input_config()
        .map_err(|e| format!("error.mic.input_config: {e}"))?;
    let sample_rate = supported.sample_rate();
    let channels = supported.channels();
    let sample_format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let mut spool = WavSpoolWriter::create(&spool_path, sample_rate, channels)
        .map_err(|e| format!("spool create: {e}"))?;

    let samples = Arc::new(SharedPcm::new());
    let samples_cb = Arc::clone(&samples);
    let shared = Arc::clone(&samples);
    let spool_error = Arc::new(Mutex::new(None));
    let spool_error_w = Arc::clone(&spool_error);
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (result_tx, result_rx) = mpsc::channel::<Result<(PathBuf, u64), String>>();
    let keep_tail = KEEP_TAIL_SECS * sample_rate as usize * channels as usize;

    // Confine device, configuration and stream to the worker.
    let handle = std::thread::spawn(move || {
        let stream = match input_stream(&device, config, sample_format, samples_cb) {
            Ok(s) => s,
            Err(e) => {
                // Finalize even an empty spool on failure and return zero samples
                // to preserve error.recording.empty behavior.
                eprintln!("build_input_stream 失敗: {e}");
                let _ = result_tx.send(spool.finalize());
                return;
            }
        };
        if let Err(e) = stream.play() {
            eprintln!("play 失敗: {e}");
            drop(stream);
            let _ = result_tx.send(spool.finalize());
            return;
        }

        // Flush at FLUSH_INTERVAL and retain the live tail.
        loop {
            match stop_rx.recv_timeout(FLUSH_INTERVAL) {
                Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    let chunk = shared.take_flush_chunk(keep_tail);
                    if !chunk.is_empty() {
                        if let Err(e) = spool.append(&chunk).and_then(|_| spool.flush()) {
                            *spool_error_w.lock().unwrap() = Some(e);
                        }
                    }
                }
            }
        }
        drop(stream); // Stop CoreAudio synchronously before draining.

        // Drain remaining samples and finalize.
        let rest = shared.take_flush_chunk(0);
        if !rest.is_empty() {
            if let Err(e) = spool.append(&rest) {
                *spool_error_w.lock().unwrap() = Some(e);
            }
        }
        let _ = result_tx.send(spool.finalize());
    });

    *guard = Some(RecordingSession {
        stop_tx,
        samples,
        result_rx,
        handle,
        sample_rate,
        channels,
        spool_error,
    });
    Ok(())
}

/// Finalize the temporary WAV and return recording metadata.
pub fn stop(state: &MicState) -> Result<MicStopInfo, String> {
    let session = state.0.lock().unwrap().take().ok_or("録音していません")?;
    let RecordingSession {
        stop_tx,
        samples,
        result_rx,
        handle,
        sample_rate,
        channels,
        spool_error,
    } = session;
    let _ = stop_tx.send(());
    let _ = handle.join();
    let (spool_path, samples_written) = result_rx
        .recv()
        .map_err(|_| "録音ワーカーが結果を返しませんでした".to_string())??;
    let spool_error = spool_error.lock().unwrap().take();
    Ok(MicStopInfo {
        spool_path,
        samples_written,
        sample_rate,
        channels,
        spool_error,
        first_sample_at: samples.first_push_at(),
    })
}

/// Share the active capture buffer with live transcription.
pub fn live_handle(state: &MicState) -> Option<(Arc<SharedPcm>, u32, u16)> {
    let guard = state.0.lock().unwrap();
    guard
        .as_ref()
        .map(|s| (Arc::clone(&s.samples), s.sample_rate, s.channels))
}

/// Compute duration from interleaved sample count, channels and rate.
pub fn duration_ms(sample_count: usize, channels: u16, sample_rate: u32) -> u64 {
    if sample_rate == 0 || channels == 0 {
        return 0;
    }
    let frames = sample_count as u64 / channels as u64;
    frames * 1000 / sample_rate as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i16_normalization() {
        assert!((normalize_i16(i16::MAX) - 0.99997).abs() < 1e-3);
        assert_eq!(normalize_i16(0), 0.0);
        assert_eq!(normalize_i16(i16::MIN), -1.0);
    }

    #[test]
    fn u16_normalization() {
        assert!(normalize_u16(0) + 1.0 < 1e-3); // 0 → ~-1.0
        assert_eq!(normalize_u16(32768), 0.0);
    }

    #[test]
    fn duration_calc() {
        assert_eq!(duration_ms(96_000, 2, 48_000), 1000); // 48k/2ch/96000 = 1000ms
        assert_eq!(duration_ms(16_000, 1, 16_000), 1000);
        assert_eq!(duration_ms(0, 2, 48_000), 0);
        assert_eq!(duration_ms(100, 0, 48_000), 0);
    }
}
