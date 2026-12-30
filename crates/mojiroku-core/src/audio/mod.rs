//! Decode audio files to 16 kHz mono f32.
//!
//! Use Symphonia for decoding, then downmix and resample.

pub mod flac;
pub mod silence;
pub mod video;

use std::fs::File;
use std::path::Path;

use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, Track};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::error::{CoreError, Result};

/// Sample rate required by Whisper.
pub const WHISPER_SAMPLE_RATE: u32 = 16_000;

/// Decode an audio file to mono 16 kHz f32 PCM.
pub fn decode_to_pcm16k_mono<P: AsRef<Path>>(path: P) -> Result<Vec<f32>> {
    let (mono, src_rate) = decode_to_mono_f32(path)?;
    Ok(resample_to_16k(&mono, src_rate))
}

/// Decode to mono f32 at the original sample rate.
fn decode_to_mono_f32<P: AsRef<Path>>(path: P) -> Result<(Vec<f32>, u32)> {
    let mut format = open_format(path.as_ref())?;

    let track = sound_track(format.as_ref())?;
    let mut track_id = track.id;
    let src_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| CoreError::Audio("unknown sample rate".into()))?;
    let mut decoder = make_decoder(track)?;

    let mut mono: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            // End of stream
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break
            }
            // Rebuild the decoder when chained Ogg streams change tracks. Reject sample rate
            // changes.
            Err(SymphoniaError::ResetRequired) => {
                let track = sound_track(format.as_ref())?;
                if track.codec_params.sample_rate != Some(src_rate) {
                    return Err(CoreError::Audio(
                        "chained stream changes the sample rate".into(),
                    ));
                }
                track_id = track.id;
                decoder = make_decoder(track)?;
                continue;
            }
            Err(e) => return Err(CoreError::Audio(format!("next_packet: {e}"))),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let channels = spec.channels.count().max(1);
                // Convert any sample format to interleaved f32 in [-1,1].
                let mut sbuf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                sbuf.copy_interleaved_ref(decoded);
                for frame in sbuf.samples().chunks(channels) {
                    let sum: f32 = frame.iter().copied().sum();
                    mono.push(sum / channels as f32);
                }
            }
            // Skip damaged packets
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(CoreError::Audio(format!("decode: {e}"))),
        }
    }

    Ok((mono, src_rate))
}

fn open_format(path: &Path) -> Result<Box<dyn FormatReader>> {
    let file = File::open(path).map_err(|e| CoreError::Io(e.to_string()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| CoreError::Audio(format!("probe: {e}")))?;
    Ok(probed.format)
}

/// The default track, or the first one that can be decoded: a video often starts with the picture.
fn sound_track(format: &dyn FormatReader) -> Result<&Track> {
    format
        .default_track()
        .into_iter()
        .chain(format.tracks())
        .find(|track| track.codec_params.sample_rate.is_some() && make_decoder(track).is_ok())
        .ok_or_else(|| CoreError::Audio("no sound that can be decoded".into()))
}

fn make_decoder(track: &Track) -> Result<Box<dyn Decoder>> {
    symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| CoreError::Audio(format!("make decoder: {e}")))
}

/// Resample mono f32 to 16 kHz with rubato.
fn resample_to_16k(input: &[f32], src_rate: u32) -> Vec<f32> {
    if src_rate == WHISPER_SAMPLE_RATE || input.is_empty() {
        return input.to_vec();
    }

    let params = SincInterpolationParameters {
        sinc_len: 256,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    };
    let chunk = 1024usize;
    let mut resampler = match SincFixedIn::<f32>::new(
        WHISPER_SAMPLE_RATE as f64 / src_rate as f64,
        2.0,
        params,
        chunk,
        1,
    ) {
        Ok(r) => r,
        Err(_) => return input.to_vec(),
    };

    let mut out: Vec<f32> =
        Vec::with_capacity(input.len() * WHISPER_SAMPLE_RATE as usize / src_rate as usize + chunk);
    let mut pos = 0;
    while pos + chunk <= input.len() {
        let wave_in = [input[pos..pos + chunk].to_vec()];
        if let Ok(wave_out) = resampler.process(&wave_in, None) {
            out.extend_from_slice(&wave_out[0]);
        }
        pos += chunk;
    }
    // Zero-pad the final partial chunk to flush the tail.
    if pos < input.len() {
        let mut last = input[pos..].to_vec();
        last.resize(chunk, 0.0);
        if let Ok(wave_out) = resampler.process(&[last], None) {
            out.extend_from_slice(&wave_out[0]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, secs: f32, freq: f32) -> Vec<f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n)
            .map(|i| (i as f32 * freq * 2.0 * std::f32::consts::PI / rate as f32).sin() * 0.5)
            .collect()
    }

    #[test]
    fn passthrough_when_already_16k() {
        let input = sine(16_000, 1.0, 440.0);
        let out = resample_to_16k(&input, 16_000);
        assert_eq!(out.len(), input.len());
    }

    #[test]
    fn resample_48k_to_16k_length_and_range() {
        let input = sine(48_000, 1.0, 440.0); // One second
        let out = resample_to_16k(&input, 48_000);
        // Expect about 16,000 samples, allowing for chunk boundaries
        assert!(
            (out.len() as i32 - 16_000).abs() < 2048,
            "resampled len = {}",
            out.len()
        );
        // Finite values in [-1,1]
        assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
    }

    #[test]
    fn resample_44100_to_16k_is_finite() {
        let input = sine(44_100, 0.5, 1000.0);
        let out = resample_to_16k(&input, 44_100);
        assert!(!out.is_empty());
        assert!(out.iter().all(|x| x.is_finite()));
    }

    // Decode formats accepted by the import picker

    /// One second of 440 Hz at half amplitude and 16 kHz.
    fn assert_one_second_440hz_at_16k(pcm: &[f32]) {
        assert!(
            (pcm.len() as i32 - 16_000).abs() < 1024,
            "decoded len = {}",
            pcm.len()
        );
        assert!(pcm.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
        let middle = &pcm[1_600..14_400];
        let crossings = middle
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        assert!(
            (694..=714).contains(&crossings),
            "zero crossings = {crossings}"
        );
        let rms = (middle.iter().map(|s| s * s).sum::<f32>() / middle.len() as f32).sqrt();
        assert!((0.3..0.4).contains(&rms), "rms = {rms}");
    }

    fn sine_i16(rate: u32) -> Vec<i16> {
        sine(rate, 1.0, 440.0)
            .into_iter()
            .map(|s| (s * i16::MAX as f32) as i16)
            .collect()
    }

    fn decode_bytes(name: &str, bytes: &[u8]) -> Vec<f32> {
        let path =
            std::env::temp_dir().join(format!("mojiroku_audio_test_{}_{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let pcm = decode_to_pcm16k_mono(&path);
        let _ = std::fs::remove_file(&path);
        pcm.unwrap()
    }

    /// AIFF COMM stores sample rates in 80-bit extended precision.
    fn ieee_extended(rate: u32) -> [u8; 10] {
        let msb = 31 - rate.leading_zeros();
        let mut out = [0u8; 10];
        out[..2].copy_from_slice(&(16_383 + msb as u16).to_be_bytes());
        out[2..].copy_from_slice(&((rate as u64) << (63 - msb)).to_be_bytes());
        out
    }

    /// Uncompressed big-endian 16-bit stereo AIFF.
    fn aiff_stereo(rate: u32, samples: &[i16]) -> Vec<u8> {
        let mut ssnd = vec![0u8; 8]; // offset, block size
        for s in samples {
            ssnd.extend_from_slice(&s.to_be_bytes()); // L
            ssnd.extend_from_slice(&s.to_be_bytes()); // R
        }
        let mut comm = Vec::new();
        comm.extend_from_slice(&2u16.to_be_bytes()); // channels
        comm.extend_from_slice(&(samples.len() as u32).to_be_bytes()); // frames
        comm.extend_from_slice(&16u16.to_be_bytes()); // bits per sample
        comm.extend_from_slice(&ieee_extended(rate));

        let mut body = b"AIFF".to_vec();
        for (id, chunk) in [(b"COMM", &comm), (b"SSND", &ssnd)] {
            body.extend_from_slice(id);
            body.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
            body.extend_from_slice(chunk);
        }
        let mut out = b"FORM".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }

    /// CRC-8 for FLAC frame headers.
    fn flac_crc8(bytes: &[u8]) -> u8 {
        let mut crc = 0u8;
        for &b in bytes {
            crc ^= b;
            for _ in 0..8 {
                crc = if crc & 0x80 != 0 {
                    (crc << 1) ^ 0x07
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    /// CRC-16 over the full FLAC frame.
    fn flac_crc16(bytes: &[u8]) -> u16 {
        let mut crc = 0u16;
        for &b in bytes {
            crc ^= (b as u16) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x8005
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    /// FLAC with uncompressed VERBATIM subframes.
    fn flac_mono_48k(samples: &[i16]) -> Vec<u8> {
        const BLOCK: usize = 4096;
        let mut out = b"fLaC".to_vec();
        out.extend_from_slice(&[0x80, 0, 0, 34]); // Final metadata block, 34-byte STREAMINFO
        out.extend_from_slice(&(BLOCK as u16).to_be_bytes()); // Minimum block length
        out.extend_from_slice(&(BLOCK as u16).to_be_bytes()); // Maximum block length
        out.extend_from_slice(&[0; 6]); // Unknown frame size range
                                        // Pack rate (20 bits), channels minus one (3), depth minus
                                        // one (5) and sample count (36)
        let packed = (48_000u64 << 44) | (15 << 36) | samples.len() as u64;
        out.extend_from_slice(&packed.to_be_bytes());
        out.extend_from_slice(&[0; 16]); // Unknown MD5

        for (n, block) in samples.chunks(BLOCK).enumerate() {
            // Sync, fixed blocks, 16-bit length, 48 kHz, mono, 16 bits and frame number
            let mut frame = vec![0xFF, 0xF8, 0x7A, 0x08, n as u8];
            frame.extend_from_slice(&(block.len() as u16 - 1).to_be_bytes());
            frame.push(flac_crc8(&frame));
            frame.push(0x02); // VERBATIM subframe
            for s in block {
                frame.extend_from_slice(&s.to_be_bytes());
            }
            let crc16 = flac_crc16(&frame);
            frame.extend_from_slice(&crc16.to_be_bytes());
            out.extend_from_slice(&frame);
        }
        out
    }

    #[test]
    fn decodes_aiff_to_16k_mono() {
        let aiff = aiff_stereo(44_100, &sine_i16(44_100));
        assert_one_second_440hz_at_16k(&decode_bytes("sine.aiff", &aiff));
    }

    #[test]
    fn decodes_flac_to_16k_mono() {
        let flac = flac_mono_48k(&sine_i16(48_000));
        assert_one_second_440hz_at_16k(&decode_bytes("sine.flac", &flac));
    }

    /// Use a small real Vorbis fixture because the format is hard to build by hand.
    /// `ffmpeg -f lavfi -i "aevalsrc=0.5*sin(2*PI*440*t):s=44100:d=1:c=stereo" -c:a vorbis
    /// -strict -2 -map_metadata -1 -fflags +bitexact -flags:a +bitexact sine_440hz_1s.ogg`
    #[test]
    fn decodes_ogg_vorbis_to_16k_mono() {
        assert_one_second_440hz_at_16k(&decode_to_pcm16k_mono(vorbis_fixture()).unwrap());
    }

    /// Decode both chained Ogg streams through the end.
    #[test]
    fn decodes_every_stream_of_a_chained_ogg() {
        let one = std::fs::read(vorbis_fixture()).unwrap();
        let pcm = decode_bytes("chained.ogg", &[one.as_slice(), one.as_slice()].concat());
        assert!(
            (pcm.len() as i32 - 32_000).abs() < 1024,
            "decoded len = {}",
            pcm.len()
        );
    }

    fn vorbis_fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sine_440hz_1s.ogg")
    }
}
