//! System audio on Windows: what every output device plays, through WASAPI loopback.
//!
//! Loopback records one device, and a call often plays in a headset while the speakers stay the
//! default. So all devices are recorded and mixed, also those that come while the recording runs.
//! `Timeline` fills the time in which a device plays nothing. Windows asks for no permission.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, DeviceId, ErrorKind, SampleFormat, Stream};

use super::{Sink, CAPTURE_SAMPLE_RATE};
use crate::audio::mix::ChunkResampler;
use crate::audio::timeline::Timeline;

/// Look for new and lost devices this often.
const LOOK_AT_DEVICES: Duration = Duration::from_secs(1);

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
    /// Changes the timeline and records what it hands out, in this order for all threads.
    fn record(&self, change: impl FnOnce(&mut Timeline, Duration) -> Vec<f32>) {
        let mut timeline = self.timeline.lock().unwrap();
        let sound = change(&mut timeline, self.began.elapsed());
        if !sound.is_empty() {
            self.sink.take_waited(&sound);
        }
    }

    /// The timeline can hand out a block later than the pause began or ended, so what counts is
    /// whether the block came in the pause (ADR-0091).
    fn block(&self, id: u64, mut sound: Vec<f32>) {
        if self.sink.samples.is_paused() {
            sound.fill(0.0);
        }
        self.record(|timeline, now| timeline.block(id, now, &sound));
    }
}

/// Mono with the front channels at full level: most sound is stereo, and the other channels of a
/// surround device are then empty.
fn to_mono(data: &[f32], channels: u16) -> Vec<f32> {
    let channels = usize::from(channels.max(1));
    let share = channels.min(2) as f32;
    data.chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / share)
        .collect()
}

fn default_output() -> Option<DeviceId> {
    cpal::default_host().default_output_device()?.id().ok()
}

/// One output device. Dropping it ends its streams.
struct Output {
    device: DeviceId,
    /// Its name in the timeline. A device that comes back gets a new one.
    id: u64,
    /// Set by the streams when the device is gone or changed its format.
    broken: Arc<AtomicBool>,
    _capture: Stream,
    /// Keeps the default device running, so that the capture does not stand still while nothing
    /// plays. The timeline can do without it, but then guesses where a sound begins.
    _silence: Option<Stream>,
}

impl Output {
    fn open(track: &Arc<Track>, device: &Device, name: DeviceId, id: u64) -> Result<Self, String> {
        let failed = |e: cpal::Error| format!("error.system_audio.capture: {e}");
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

        let silence = (default_output().as_ref() == Some(&name))
            .then(|| {
                device
                    .build_output_stream(
                        config,
                        |data: &mut [f32], _: &_| data.fill(0.0),
                        on_error(&broken),
                        None,
                    )
                    .and_then(|stream| stream.play().map(|()| stream))
                    .inspect_err(|e| eprintln!("system audio: no silent stream: {e}"))
                    .ok()
            })
            .flatten();

        let to = Arc::clone(track);
        // One for the whole stream: rounding each block would make the track longer and longer.
        let mut resampler = ChunkResampler::new(rate, CAPTURE_SAMPLE_RATE);
        let capture = device
            .build_input_stream(
                config,
                move |data: &[f32], _: &_| {
                    to.block(id, resampler.process(&to_mono(data, channels)));
                },
                on_error(&broken),
                None,
            )
            .map_err(failed)?;
        track.timeline.lock().unwrap().open(id);
        if let Err(e) = capture.play() {
            track.timeline.lock().unwrap().close(id);
            return Err(failed(e));
        }
        Ok(Self {
            device: name,
            id,
            broken,
            _capture: capture,
            _silence: silence,
        })
    }
}

/// The running capture. It stays on the thread that opened it.
pub(super) struct Capture {
    track: Arc<Track>,
    outputs: Vec<Output>,
    next_id: u64,
    /// Devices that did not open, to report each one once.
    refused: Vec<DeviceId>,
    looked: Instant,
}

impl Capture {
    pub(super) fn open(sink: Sink) -> Result<Self, String> {
        // The recording starts now, not with the first block: `Timeline` fills up to that.
        sink.take_waited(&[0.0]);
        let mut capture = Self {
            track: Arc::new(Track {
                sink,
                began: Instant::now(),
                timeline: Mutex::new(Timeline::new(CAPTURE_SAMPLE_RATE)),
            }),
            outputs: Vec::new(),
            next_id: 0,
            refused: Vec::new(),
            looked: Instant::now(),
        };
        let error = capture.follow_devices();
        if capture.outputs.is_empty() {
            return Err(error.unwrap_or_else(|| "error.system_audio.no_output".into()));
        }
        Ok(capture)
    }

    /// Opens the devices that are new and closes those that are gone. Returns the last error.
    fn follow_devices(&mut self) -> Option<String> {
        let devices: Vec<(DeviceId, Device)> = match cpal::default_host().output_devices() {
            Ok(devices) => devices
                .filter_map(|device| Some((device.id().ok()?, device)))
                .collect(),
            Err(e) => return Some(format!("error.system_audio.capture: {e}")),
        };
        let track = &self.track;
        self.outputs.retain(|output| {
            let stays = !output.broken.load(Ordering::Relaxed)
                && devices.iter().any(|(name, _)| *name == output.device);
            if !stays {
                track.timeline.lock().unwrap().close(output.id);
            }
            stays
        });
        self.refused
            .retain(|name| devices.iter().any(|(there, _)| there == name));

        let mut error = None;
        for (name, device) in devices {
            if self.outputs.iter().any(|output| output.device == name) {
                continue;
            }
            self.next_id += 1;
            match Output::open(&self.track, &device, name.clone(), self.next_id) {
                Ok(output) => {
                    self.refused.retain(|refused| *refused != name);
                    self.outputs.push(output);
                }
                // Tried again at the next look.
                Err(e) => {
                    if !self.refused.contains(&name) {
                        eprintln!("system audio: {e}");
                        self.refused.push(name);
                    }
                    error = Some(e);
                }
            }
        }
        error
    }

    /// Called every `TICK`: follow the devices, and fill time without sound.
    pub(super) fn look(&mut self) {
        if self.looked.elapsed() >= LOOK_AT_DEVICES {
            self.looked = Instant::now();
            self.follow_devices();
            // The screen of the recording tells the user.
            let lost = self.outputs.is_empty()
                || default_output().is_some_and(|name| self.refused.contains(&name));
            let monitor = &self.track.sink.silence;
            monitor.output_lost.store(lost, Ordering::Relaxed);
        }
        self.track.record(Timeline::tick);
    }

    pub(super) fn close(self) {
        for output in self.outputs {
            let id = output.id;
            drop(output);
            self.track.timeline.lock().unwrap().close(id);
        }
        self.track.record(Timeline::finish);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::spool::SharedPcm;
    use crate::system_audio::SilenceMonitor;

    #[test]
    fn the_sound_of_a_pause_does_not_come_out_after_it() {
        let samples = Arc::new(SharedPcm::new());
        let track = Track {
            sink: Sink {
                samples: Arc::clone(&samples),
                silence: Arc::new(SilenceMonitor::new()),
                began: Instant::now(),
            },
            began: Instant::now(),
            timeline: Mutex::new(Timeline::new(CAPTURE_SAMPLE_RATE)),
        };
        // The second device plays nothing, so the block of the first one waits for it.
        track.timeline.lock().unwrap().open(1);
        track.timeline.lock().unwrap().open(2);
        samples.set_paused(true);
        track.block(1, vec![0.5; 480]);
        samples.set_paused(false);
        track.record(Timeline::finish);
        assert_eq!(samples.take_peak(), 0.0);

        // Nor does the pause take away what came before it.
        track.timeline.lock().unwrap().open(3);
        track.block(3, vec![0.5; 480]);
        samples.set_paused(true);
        track.record(Timeline::finish);
        assert_eq!(samples.take_peak(), 0.5);
    }
}
