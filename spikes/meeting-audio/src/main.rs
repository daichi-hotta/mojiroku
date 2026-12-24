//! Phase 7 experiment measuring ScreenCaptureKit audio and TCC behavior in an ad hoc macOS app.
//!
//! For ADR-0017, test Rust binding v8 on macOS 26.5, permission prompts and callbacks, nonzero RMS,
//! actual sample format and permission changes across rebuilds.
//!
//! Run meeting-audio-spike [seconds] [output.wav] during playback. Defaults to 20 seconds and
//! ~/Desktop/mojiroku-spike-capture.wav. Expect nonzero RMS and audible remote audio.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use screencapturekit::prelude::*;

/// Build tag updated by package.sh.
const BUILD_TAG: &str = include_str!("build_tag.txt");

/// Decode little-endian bytes as f32.
fn bytes_to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

/// Log when launching through open MojirokuSpike.app.
fn flog(path: &str, msg: &str) {
    eprintln!("{msg}");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{msg}");
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let out_path = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| format!("{home}/Desktop/mojiroku-spike-capture.wav"));
    let log_path = format!("{home}/Desktop/mojiroku-spike-log.txt");
    // Start each run with a fresh log.
    let _ = std::fs::write(&log_path, "");

    flog(&log_path, "== mojiroku Phase 7 system-audio spike ==");
    flog(&log_path, &format!("build_tag={} (identifies cdhash)", BUILD_TAG.trim()));
    flog(&log_path, &format!("launched. capture={secs}s out={out_path}"));
    flog(&log_path, "[1] Calling SCShareableContent::get(). Expect a screen and system audio permission prompt.");

    // This request triggers TCC permission checks.
    let content = match SCShareableContent::get() {
        Ok(c) => c,
        Err(e) => {
            flog(&log_path, &format!("[!] SCShareableContent::get() failed: {e:?}"));
            flog(&log_path, "    Permission denied or capture unsupported. Check System Settings > Privacy & Security >");
            flog(&log_path, "      Screen & System Audio Recording and try again.");
            return Err(Box::new(e));
        }
    };
    let displays = content.displays();
    let display = displays.first().ok_or("no display found")?;
    flog(&log_path, &format!("[2] OK: displays={}. Capturing system audio from the first display.", displays.len()));

    // Capture system audio for the whole display.
    let filter = SCContentFilter::create()
        .with_display(display)
        .with_excluding_windows(&[])
        .build();

    // Minimize video overhead because SCK still requires video.
    let config = SCStreamConfiguration::new()
        .with_width(2)
        .with_height(2)
        .with_captures_audio(true)
        .with_sample_rate(48_000_i32)
        .with_channel_count(2_i32)
        .with_excludes_current_process_audio(true);

    let samples: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let audio_cbs = Arc::new(AtomicU64::new(0));
    let video_cbs = Arc::new(AtomicU64::new(0));
    let peak_rms = Arc::new(Mutex::new(0.0_f32));

    let mut stream = SCStream::new(&filter, &config);

    // Register a no-op screen handler to avoid known warnings.
    {
        let video_cbs = Arc::clone(&video_cbs);
        stream.add_output_handler(
            move |_sample: CMSampleBuffer, of_type: SCStreamOutputType| {
                if matches!(of_type, SCStreamOutputType::Screen) {
                    video_cbs.fetch_add(1, Ordering::Relaxed);
                }
            },
            SCStreamOutputType::Screen,
        );
    }

    // Read AudioBufferList in the audio callback.
    {
        let samples = Arc::clone(&samples);
        let audio_cbs = Arc::clone(&audio_cbs);
        let peak_rms = Arc::clone(&peak_rms);
        stream.add_output_handler(
            move |sample: CMSampleBuffer, of_type: SCStreamOutputType| {
                if !matches!(of_type, SCStreamOutputType::Audio) {
                    return;
                }
                let n = audio_cbs.fetch_add(1, Ordering::Relaxed);
                let Some(list) = sample.audio_buffer_list() else {
                    if n < 3 {
                        eprintln!("[audio] cb#{n}: audio_buffer_list() = None");
                    }
                    return;
                };

                // Decode each buffer as f32 and distinguish planar from interleaved data.
                let bufs: Vec<(u32, Vec<f32>)> = list
                    .iter()
                    .map(|b| (b.number_channels, bytes_to_f32(b.data())))
                    .collect();

                let mono: Vec<f32> = if bufs.len() > 1 {
                    // Average one channel per buffer for each frame.
                    let frames = bufs.iter().map(|(_, d)| d.len()).min().unwrap_or(0);
                    (0..frames)
                        .map(|i| {
                            let sum: f32 = bufs.iter().map(|(_, d)| d[i]).sum();
                            sum / bufs.len() as f32
                        })
                        .collect()
                } else if let Some((ch, data)) = bufs.first() {
                    let ch = (*ch).max(1) as usize;
                    if ch <= 1 {
                        data.clone()
                    } else {
                        // Average each interleaved channel group.
                        data.chunks_exact(ch)
                            .map(|fr| fr.iter().sum::<f32>() / ch as f32)
                            .collect()
                    }
                } else {
                    Vec::new()
                };

                // Check for nonzero RMS.
                let rms = if mono.is_empty() {
                    0.0
                } else {
                    (mono.iter().map(|x| x * x).sum::<f32>() / mono.len() as f32).sqrt()
                };
                if let Ok(mut pr) = peak_rms.lock() {
                    if rms > *pr {
                        *pr = rms;
                    }
                }

                if n < 5 || n % 50 == 0 {
                    eprintln!(
                        "[audio] cb#{n}: buffers={} ch0={} frames(mono)={} rms={:.5}",
                        bufs.len(),
                        bufs.first().map(|(c, _)| *c).unwrap_or(0),
                        mono.len(),
                        rms
                    );
                }

                if let Ok(mut s) = samples.lock() {
                    s.extend_from_slice(&mono);
                }
            },
            SCStreamOutputType::Audio,
        );
    }

    flog(&log_path, &format!("[3] start_capture() — {secs} seconds. Play music or join a call..."));
    let t0 = Instant::now();
    stream.start_capture()?;
    std::thread::sleep(std::time::Duration::from_secs(secs));
    stream.stop_capture()?;
    let elapsed = t0.elapsed().as_secs_f64();

    let mono = samples.lock().unwrap().clone();
    let audio_n = audio_cbs.load(Ordering::Relaxed);
    let video_n = video_cbs.load(Ordering::Relaxed);
    let pr = *peak_rms.lock().unwrap();
    // Write WAV at the requested 48 kHz.
    const REQUESTED_RATE: u32 = 48_000;
    let frames_per_sec = if elapsed > 0.0 { mono.len() as f64 / elapsed } else { 0.0 };

    flog(&log_path, "\n== Results ==");
    flog(&log_path, &format!("audio callbacks : {audio_n}"));
    flog(&log_path, &format!("video callbacks : {video_n}"));
    flog(&log_path, &format!("mono frames     : {}", mono.len()));
    flog(&log_path, &format!("elapsed         : {elapsed:.2}s"));
    flog(&log_path, &format!("requested rate  : {REQUESTED_RATE} Hz (WAV sample rate)"));
    flog(&log_path, &format!("frames/elapsed  : {frames_per_sec:.0} /s (expect ~48000 for continuous audio. Large differences may indicate gating or a different rate)"));
    flog(&log_path, &format!("peak RMS        : {pr:.5}  → {}", if pr > 1e-4 { "Audio detected" } else { "Near silence. Check playback and permissions." }));

    if mono.is_empty() {
        flog(&log_path, "[!] No samples. TCC may have denied access or capture may be unsupported. Skipping WAV export.");
        return Ok(());
    }

    // Write mono WAV at 48 kHz.
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: REQUESTED_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&out_path, spec)?;
    for &x in &mono {
        let v = (x.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        w.write_sample(v)?;
    }
    w.finalize()?;
    flog(&log_path, &format!("[4] Saved WAV: {out_path}"));
    flog(&log_path, &format!("    Run afplay '{out_path}' to check the remote audio."));
    Ok(())
}
