//! System audio on Windows: what the default output device plays, through WASAPI loopback.
//!
//! Loopback delivers nothing while no app plays, so a silent stream plays along, and `Timeline` fills
//! what is still missing. When the user changes to another output device, for example headphones, the
//! capture follows. Windows asks for no permission.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, ErrorKind, SampleFormat, Stream};

use super::{to_playback_mono, Sink, CAPTURE_SAMPLE_RATE};
use crate::audio::timeline::Timeline;

/// Look for another default device this often.
const LOOK_AT_DEVICE: Duration = Duration::from_secs(1);

pub fn check_permission() -> bool {
    true
}

/// The recording and its clock. The blocks of every device go through here.
struct Track {
    sink: Sink,
    began: Instant,
    timeline: Mutex<Timeline>,
}

impl Track {
    fn block(&self, mono: &[f32]) {
        let mut timeline = self.timeline.lock().unwrap();
        self.silence(timeline.before_block(self.began.elapsed(), mono.len()));
        self.sink.take(mono);
    }

    fn no_block(&self) {
        let mut timeline = self.timeline.lock().unwrap();
        self.silence(timeline.without_block(self.began.elapsed()));
    }

    fn silence(&self, samples: usize) {
        if samples > 0 {
            self.sink.take(&vec![0.0; samples]);
        }
    }
}

/// One output device while it is the default. Dropping it ends its streams.
struct Output {
    id: DeviceId,
    /// Set by the streams when the device is gone or changed its format.
    broken: Arc<AtomicBool>,
    _capture: Stream,
    /// Without it the capture works too, but stands still while nothing plays.
    _silence: Option<Stream>,
}

impl Output {
    fn open(track: &Arc<Track>) -> Result<Self, String> {
        let failed = |e: cpal::Error| format!("error.system_audio.capture: {e}");
        let host = cpal::default_host();
        let id = default_output().ok_or("error.system_audio.no_output")?;
        // The device itself, not "the default": cpal moves a stream of the default device to the
        // next one, and nobody knows whether loopback comes along.
        let device = host
            .output_devices()
            .map_err(failed)?
            .find(|device| device.id().is_ok_and(|other| other == id))
            .ok_or("error.system_audio.no_output")?;
        let supported = device.default_output_config().map_err(failed)?;
        if supported.sample_format() != SampleFormat::F32 {
            // The mixer of Windows works with f32 on every device.
            return Err(format!(
                "error.system_audio.capture: {:?}",
                supported.sample_format()
            ));
        }
        let (rate, channels) = (supported.sample_rate(), supported.channels());
        let config: cpal::StreamConfig = supported.into();

        let broken = Arc::new(AtomicBool::new(false));
        let on_error = |broken: &Arc<AtomicBool>| {
            let broken = Arc::clone(broken);
            move |e: cpal::Error| match e.kind() {
                ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
                _ => {
                    eprintln!("system audio: {e}");
                    broken.store(true, Ordering::Relaxed);
                }
            }
        };

        let silence = device
            .build_output_stream(
                config.clone(),
                |data: &mut [f32], _: &_| data.fill(0.0),
                on_error(&broken),
                None,
            )
            .and_then(|stream| stream.play().map(|()| stream))
            .inspect_err(|e| eprintln!("system audio: no silent stream: {e}"))
            .ok();

        let to = Arc::clone(track);
        let capture = device
            .build_input_stream(
                config,
                move |data: &[f32], _: &_| {
                    to.block(&to_playback_mono(
                        data.to_vec(),
                        channels,
                        rate,
                        CAPTURE_SAMPLE_RATE,
                    ));
                },
                on_error(&broken),
                None,
            )
            .map_err(failed)?;
        capture.play().map_err(failed)?;
        Ok(Self {
            id,
            broken,
            _capture: capture,
            _silence: silence,
        })
    }

    fn is_current(&self) -> bool {
        !self.broken.load(Ordering::Relaxed)
            // For a moment there can be none while the user changes it. This one may go on.
            && default_output().is_none_or(|id| id == self.id)
    }
}

fn default_output() -> Option<DeviceId> {
    cpal::default_host().default_output_device()?.id().ok()
}

/// The running capture. It stays on the thread that opened it.
pub(super) struct Capture {
    track: Arc<Track>,
    /// `None` while there is no output device.
    output: Option<Output>,
    looked: Instant,
}

impl Capture {
    pub(super) fn open(sink: Sink) -> Result<Self, String> {
        // The recording starts now, not with the first block: `Timeline` fills up to that.
        sink.take(&[0.0]);
        let track = Arc::new(Track {
            sink,
            began: Instant::now(),
            timeline: Mutex::new(Timeline::new(CAPTURE_SAMPLE_RATE)),
        });
        let output = Some(Output::open(&track)?);
        Ok(Self {
            track,
            output,
            looked: Instant::now(),
        })
    }

    /// Called every `TICK`: follow the user to another device, and fill time without sound.
    pub(super) fn look(&mut self) {
        if self.looked.elapsed() >= LOOK_AT_DEVICE {
            self.looked = Instant::now();
            if !self.output.as_ref().is_some_and(Output::is_current) {
                // Ends the old streams first, so that no block of theirs comes in between.
                self.output = None;
                self.track.timeline.lock().unwrap().interrupted();
                match Output::open(&self.track) {
                    Ok(output) => self.output = Some(output),
                    // Tried again at the next look.
                    Err(e) => eprintln!("system audio: {e}"),
                }
            }
        }
        self.track.no_block();
    }

    pub(super) fn close(self) {
        drop(self.output);
        self.track.no_block();
    }
}
