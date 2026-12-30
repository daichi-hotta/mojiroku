//! System audio on macOS with ScreenCaptureKit (ADR-0017).
//!
//! The stream can lose the sound of an app for good (ADR-0078). The worker then sets up the sound of
//! the same stream again; opening another stream did not help.
//!
//! SCShareableContent::get checks TCC access (ADR-0017). Even after success, macOS 26.5 bugs or
//! Sequoia permission expiry can produce zero PCM
//!   while callbacks continue. Track peak RMS and the last audible block for silence warnings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use screencapturekit::prelude::*;

use super::{Sink, CAPTURE_SAMPLE_RATE};
use crate::audio::capture_loss::CaptureWatch;

/// Stop waits at most this long for a new setup of the sound, which takes about 0.1 s.
const SETUP_TIMEOUT: Duration = Duration::from_secs(2);
/// When macOS refuses to turn the sound off or on, try again after this pause.
const SWITCH_PAUSE: Duration = Duration::from_millis(500);
/// Turning it off is given up after this many tries; the next report begins again.
const OFF_TRIES: usize = 5;

/// SCK may return native 48 kHz stereo. `CAPTURE_SAMPLE_RATE` is the requested rate, also of the WAV,
/// because estimated rates distorted pitch. Diagnose mismatches separately using frames and elapsed
/// time.
const CAPTURE_CHANNELS: i32 = 2;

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

fn configuration(with_sound: bool) -> SCStreamConfiguration {
    // SCK requires video, so discard a dummy 2x2 image. Exclude this process's audio.
    SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_captures_audio(with_sound)
        .with_sample_rate(CAPTURE_SAMPLE_RATE as i32)
        .with_channel_count(CAPTURE_CHANNELS)
        .with_excludes_current_process_audio(true)
}

/// Turn the sound of a running stream off or on, up to `tries` times until it works or Stop comes.
fn switch_sound(stream: &SCStream, on: bool, tries: usize, stopping: &AtomicBool) -> bool {
    for n in 0..tries {
        let Err(e) = stream.update_configuration(&configuration(on)) else {
            return true;
        };
        if n == 0 {
            let to = if on { "on" } else { "off" };
            eprintln!("system audio: the sound could not be turned {to}: {e:?}");
        }
        if stopping.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(SWITCH_PAUSE);
    }
    false
}

/// Turn the sound of a running stream off and on, which brings lost sound back (ADR-0078). On a
/// thread of its own, so that macOS cannot hold up the recording or Stop. The receiver is closed at
/// the end.
fn set_up_sound_again(
    stream: &Arc<SCStream>,
    watch: &Arc<Mutex<CaptureWatch>>,
    stopping: &Arc<AtomicBool>,
) -> Receiver<()> {
    let (done_tx, done_rx) = mpsc::channel();
    let (stream, watch, stopping) = (stream.clone(), watch.clone(), stopping.clone());
    std::thread::spawn(move || {
        let _done = done_tx;
        let began = Instant::now();
        let before = {
            let mut watch = watch.lock().unwrap();
            watch.repair_begins();
            watch.before_zeros()
        };
        // Once the sound is off, do not give up turning it on before Stop.
        let repaired = switch_sound(&stream, false, OFF_TRIES, &stopping)
            && switch_sound(&stream, true, usize::MAX, &stopping);
        watch.lock().unwrap().repair_ended();
        if repaired {
            eprintln!(
                "system audio: no or broken sound, set up again in {} ms, before it in 0.1/1/5/20 ms {before:.6?}",
                began.elapsed().as_millis()
            );
        }
    });
    done_rx
}

/// A running stream. It stays on the thread that opened it.
pub(super) struct Capture {
    stream: Arc<SCStream>,
    watch: Arc<Mutex<CaptureWatch>>,
    lost: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
    setup: Option<Receiver<()>>,
}

impl Capture {
    pub(super) fn open(sink: Sink) -> Result<Self, String> {
        // Check TCC and fetch shareable content. The i18n dictionary supplies System Settings
        // instructions.
        let content = SCShareableContent::get()
            .map_err(|e| format!("error.system_audio.permission: {e:?}"))?;
        let displays = content.displays();
        let display = displays.first().ok_or("error.system_audio.no_display")?;

        // Capture audio across the display without excluding windows.
        let filter = SCContentFilter::create()
            .with_display(display)
            .with_excluding_windows(&[])
            .build();

        let mut stream = SCStream::new(&filter, &configuration(true));

        // Register a no-op screen handler to match the tested configuration.
        stream.add_output_handler(
            |_sample: CMSampleBuffer, _of_type: SCStreamOutputType| {},
            SCStreamOutputType::Screen,
        );

        // Downmix audio to mono, append it, track RMS and watch for lost sound.
        let watch = Arc::new(Mutex::new(CaptureWatch::new(CAPTURE_SAMPLE_RATE)));
        let lost = Arc::new(AtomicBool::new(false));
        let (watch_cb, lost_cb) = (Arc::clone(&watch), Arc::clone(&lost));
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
                let (mono, seems_lost) =
                    watch_cb.lock().unwrap().accept(at, downmix_to_mono(&bufs));
                if seems_lost {
                    lost_cb.store(true, Ordering::Relaxed);
                }
                sink.take(&mono);
            },
            SCStreamOutputType::Audio,
        );

        stream
            .start_capture()
            .map_err(|e| format!("システム音声キャプチャの開始に失敗: {e:?}"))?;
        Ok(Self {
            stream: Arc::new(stream),
            watch,
            lost,
            stopping: Arc::new(AtomicBool::new(false)),
            setup: None,
        })
    }

    /// Called every `TICK`: bring lost sound back.
    pub(super) fn look(&mut self) {
        let seems_lost = self.lost.swap(false, Ordering::Relaxed);
        let running = self
            .setup
            .as_ref()
            .is_some_and(|done| done.try_recv() == Err(TryRecvError::Empty));
        if !running {
            self.setup =
                seems_lost.then(|| set_up_sound_again(&self.stream, &self.watch, &self.stopping));
        }
    }

    pub(super) fn close(self) {
        self.stopping.store(true, Ordering::Relaxed);
        if let Some(done) = self.setup {
            let _ = done.recv_timeout(SETUP_TIMEOUT);
        }
        let _ = self.stream.stop_capture();
    }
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
}
