//! Keep a 16-bit WAV file as FLAC: the same samples in less space.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use flacenc::bitsink::ByteSink;
use flacenc::component::{BitRepr, Stream};
use flacenc::error::Verify;
use flacenc::source::{Context, Fill, FrameBuf};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::Decoder;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatReader;

use crate::error::{CoreError, Result};

/// Samples per channel in one FLAC frame, as in the reference encoder.
const BLOCK: usize = 4096;

fn audio(what: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::Audio(format!("{what}: {e}"))
}

/// Reads the samples of a 16-bit WAV or FLAC file piece by piece, exactly as they were recorded.
/// Damaged audio is an error, not a gap.
pub struct Pcm16Reader {
    source: Source,
    pub channels: u16,
    pub sample_rate: u32,
}

enum Source {
    Wav(hound::WavReader<BufReader<File>>),
    Flac {
        format: Box<dyn FormatReader>,
        decoder: Box<dyn Decoder>,
        /// Decoded, not handed out yet.
        ready: VecDeque<i16>,
        /// Samples that the header promises and that were not decoded yet.
        missing: Option<u64>,
    },
}

impl Pcm16Reader {
    pub fn open(path: &Path) -> Result<Self> {
        // By the content, because a file that is still being checked has another name.
        let mut start = Vec::new();
        File::open(path)
            .and_then(|file| file.take(4).read_to_end(&mut start))
            .map_err(|e| CoreError::Io(e.to_string()))?;
        let is_flac = start == b"fLaC";
        let (source, channels, sample_rate, bits) = if is_flac {
            let format = super::open_format(path)?;
            let track = super::default_track(format.as_ref())?;
            let params = &track.codec_params;
            let (Some(channels), Some(rate), Some(bits)) =
                (params.channels, params.sample_rate, params.bits_per_sample)
            else {
                return Err(CoreError::Audio("incomplete FLAC header".into()));
            };
            let decoder = super::make_decoder(track)?;
            let ready = VecDeque::new();
            let channels = channels.count() as u16;
            let missing = params.n_frames.map(|n| n * u64::from(channels));
            (
                Source::Flac {
                    format,
                    decoder,
                    ready,
                    missing,
                },
                channels,
                rate,
                bits,
            )
        } else {
            let reader = hound::WavReader::open(path).map_err(|e| audio("open wav", e))?;
            let spec = reader.spec();
            // Float samples have 32 bits, so the check below refuses them too.
            let bits = spec.bits_per_sample.into();
            (Source::Wav(reader), spec.channels, spec.sample_rate, bits)
        };
        if bits != 16 {
            return Err(CoreError::Audio(format!("{bits} bits per sample, not 16")));
        }
        Ok(Self {
            source,
            channels: channels.max(1),
            sample_rate,
        })
    }

    /// The next `want` samples, channels interleaved. Fewer only at the end.
    pub fn read(&mut self, want: usize) -> Result<Vec<i16>> {
        match &mut self.source {
            Source::Wav(reader) => reader
                .samples::<i16>()
                .take(want)
                .collect::<std::result::Result<_, _>>()
                .map_err(|e| audio("read wav", e)),
            Source::Flac {
                format,
                decoder,
                ready,
                missing,
            } => {
                while ready.len() < want {
                    let packet = match format.next_packet() {
                        Ok(packet) => packet,
                        Err(SymphoniaError::IoError(e))
                            if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                        {
                            if missing.is_some_and(|n| n > 0) {
                                return Err(audio("read flac", "the end is missing"));
                            }
                            break;
                        }
                        Err(e) => return Err(audio("read flac", e)),
                    };
                    let decoded = decoder
                        .decode(&packet)
                        .map_err(|e| audio("decode flac", e))?;
                    let mut samples =
                        SampleBuffer::<i16>::new(decoded.capacity() as u64, *decoded.spec());
                    samples.copy_interleaved_ref(decoded);
                    ready.extend(samples.samples());
                    if let Some(n) = missing {
                        *n = n.saturating_sub(samples.len() as u64);
                    }
                }
                Ok(ready.drain(..want.min(ready.len())).collect())
            }
        }
    }
}

/// A complete FLAC copy of a WAV file, ready to take its place. Dropped before that, it goes away.
pub struct Copy {
    wav: PathBuf,
    /// Not named .flac until it takes the place, so nobody reads half a file after a crash.
    part: PathBuf,
    /// `silence::changes` of the WAV file before the first sample was read.
    changes: u64,
}

/// Make a FLAC copy beside a 16-bit WAV file and read it back: it holds the same samples.
/// Stops when the work on this thread is cancelled (`crate::cancel`).
pub fn copy_of(wav: &Path) -> Result<Copy> {
    loop {
        let copy = Copy {
            wav: wav.to_path_buf(),
            part: wav.with_extension("flac-part"),
            changes: super::silence::changes(wav),
        };
        encode(wav, &copy.part, &(0..0))?;
        match same_samples(wav, &copy.part, &(0..0)) {
            // A passage was silenced while the copy was made (ADR-0095).
            Err(CoreError::Audio(_)) if copy.changes != super::silence::changes(wav) => {}
            same => return same.map(|()| copy),
        }
    }
}

impl Copy {
    /// Replace the WAV file. If it was deleted meanwhile, its audio must not come back, and neither must a
    /// passage that was silenced: that is `Cancelled`.
    pub fn take_the_place(self) -> Result<PathBuf> {
        let io = |e: std::io::Error| CoreError::Io(e.to_string());
        if self.changes != super::silence::changes(&self.wav) {
            return Err(CoreError::Cancelled);
        }
        std::fs::metadata(&self.wav).map_err(io)?;
        let flac = self.wav.with_extension("flac");
        std::fs::rename(&self.part, &flac).map_err(io)?;
        std::fs::remove_file(&self.wav).map_err(io)?;
        Ok(flac)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.part);
    }
}

/// Write the samples of a 16-bit WAV or FLAC file as a WAV file.
pub fn write_wav(from: &Path, to: &Path) -> Result<()> {
    let mut reader = Pcm16Reader::open(from)?;
    let spec = hound::WavSpec {
        channels: reader.channels,
        sample_rate: reader.sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut wav = hound::WavWriter::create(to, spec).map_err(|e| audio("write wav", e))?;
    loop {
        let samples = reader.read(BLOCK * 16)?;
        if samples.is_empty() {
            return wav.finalize().map_err(|e| audio("write wav", e));
        }
        for sample in samples {
            wav.write_sample(sample)
                .map_err(|e| audio("write wav", e))?;
        }
    }
}

/// Block by block, so an hour of audio does not have to fit in memory. The frames `silent` become silence.
pub(super) fn encode(from: &Path, out: &Path, silent: &Range<u64>) -> Result<()> {
    let io = |e: std::io::Error| CoreError::Io(e.to_string());
    let mut reader = Pcm16Reader::open(from)?;
    let channels = reader.channels as usize;
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| audio("flac settings", e))?;
    let mut stream = Stream::new(reader.sample_rate as usize, channels, 16)
        .map_err(|e| audio("flac header", e))?;
    let info = stream.stream_info_mut();
    info.set_block_sizes(BLOCK, BLOCK)
        .map_err(|e| audio("flac header", e))?;
    let mut block = FrameBuf::with_size(channels, BLOCK).map_err(|e| audio("flac block", e))?;
    let mut context = Context::new(16, channels);

    let mut file = BufWriter::new(File::create(out).map_err(io)?);
    // The header without frames. It is written again at the end, with the length and checksum.
    file.write_all(&bytes(&stream)?).map_err(io)?;
    loop {
        crate::cancel::check()?;
        let mut samples = reader.read(BLOCK * channels)?;
        mute(
            &mut samples,
            context.total_samples() as u64,
            channels,
            silent,
        );
        let samples: Vec<i32> = samples.into_iter().map(i32::from).collect();
        if samples.is_empty() {
            break;
        }
        block
            .fill_interleaved(&samples)
            .and_then(|()| context.fill_interleaved(&samples))
            .map_err(|e| audio("flac block", e))?;
        let number = context.current_frame_number().unwrap_or(0);
        let frame = flacenc::encode_fixed_size_frame(&config, &block, number, stream.stream_info())
            .map_err(|e| audio("flac frame", e))?;
        file.write_all(&bytes(&frame)?).map_err(io)?;
    }
    let info = stream.stream_info_mut();
    info.set_total_samples(context.total_samples());
    info.set_md5_digest(&context.md5_digest());
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    file.write_all(&bytes(&stream)?).map_err(io)?;
    // The WAV file is deleted next, so the new one must be on the disk, not only in a cache.
    file.into_inner()
        .map_err(|e| io(e.into_error()))?
        .sync_all()
        .map_err(io)
}

fn bytes(part: &impl BitRepr) -> Result<Vec<u8>> {
    let mut sink = ByteSink::new();
    part.write(&mut sink).map_err(|e| audio("flac bytes", e))?;
    Ok(sink.into_inner())
}

/// Silence those of `samples` that are in the frames `silent`. The first of them is in frame `at`.
fn mute(samples: &mut [i16], at: u64, channels: usize, silent: &Range<u64>) {
    for (frame, samples) in (at..).zip(samples.chunks_mut(channels)) {
        if silent.contains(&frame) {
            samples.fill(0);
        }
    }
}

/// Whether `b` holds the samples of `a`, with silence in the frames `silent`.
pub(super) fn same_samples(a: &Path, b: &Path, silent: &Range<u64>) -> Result<()> {
    let (mut a, mut b) = (Pcm16Reader::open(a)?, Pcm16Reader::open(b)?);
    let mut same = (a.channels, a.sample_rate) == (b.channels, b.sample_rate);
    let (channels, mut at) = (a.channels as usize, 0);
    while same {
        crate::cancel::check()?;
        let mut samples = a.read(BLOCK * 16 * channels)?;
        mute(&mut samples, at, channels, silent);
        at += (samples.len() / channels) as u64;
        same = samples == b.read(BLOCK * 16 * channels)?;
        if samples.is_empty() {
            break;
        }
    }
    if same {
        Ok(())
    } else {
        Err(CoreError::Audio("the FLAC copy has other samples".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mojiroku-flac-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_wav_file(path: &Path, channels: u16, samples: &[i16]) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(path, spec).unwrap();
        for s in samples {
            wav.write_sample(*s).unwrap();
        }
        wav.finalize().unwrap();
    }

    /// Quiet, loud and clipped parts, silence, and noise without a pattern.
    fn sound(len: usize) -> Vec<i16> {
        let mut noise = 1u32;
        (0..len)
            .map(|i| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                match i / 3_000 % 5 {
                    0 => ((i as f32 * 0.05).sin() * 300.0) as i16,
                    1 => ((i as f32 * 0.05).sin() * 60_000.0) as i16,
                    2 => 0,
                    3 => (noise >> 16) as i16,
                    _ => [i16::MIN, i16::MAX][i % 2],
                }
            })
            .collect()
    }

    fn replace_wav(wav: &Path) -> Result<PathBuf> {
        copy_of(wav)?.take_the_place()
    }

    fn read_all(path: &Path, piece: usize) -> Vec<i16> {
        let mut reader = Pcm16Reader::open(path).unwrap();
        let mut all = Vec::new();
        loop {
            let samples = reader.read(piece).unwrap();
            if samples.is_empty() {
                return all;
            }
            all.extend(samples);
        }
    }

    #[test]
    fn a_wav_file_becomes_flac_with_the_same_samples() {
        let dir = folder("same");
        // Also lengths whose last block is a single sample or too short for a prediction.
        for (channels, frames) in [
            (1, 1),
            (1, 31),
            (1, BLOCK),
            (1, BLOCK + 1),
            (1, 40_000),
            (2, 1),
            (2, 40_001),
        ] {
            let wav = dir.join("r-mic.wav");
            let samples = sound(frames * channels as usize);
            write_wav_file(&wav, channels, &samples);
            let flac = replace_wav(&wav).unwrap_or_else(|e| panic!("{channels}x{frames}: {e}"));
            assert_eq!(flac, dir.join("r-mic.flac"));
            assert!(!wav.exists());
            for piece in [1_000, 1 << 20] {
                assert!(read_all(&flac, piece) == samples, "{channels}x{frames}");
            }
            let reader = Pcm16Reader::open(&flac).unwrap();
            assert_eq!((reader.channels, reader.sample_rate), (channels, 48_000));
            // An export is a WAV file with the same samples again.
            write_wav(&flac, &wav).unwrap();
            assert!(read_all(&wav, 1_000) == samples);
            std::fs::remove_file(&wav).unwrap();
        }
        // Nothing else is left behind.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_transcription_hears_the_same() {
        let dir = folder("transcription");
        let wav = dir.join("r.wav");
        write_wav_file(&wav, 1, &sound(48_000));
        let before = super::super::decode_to_pcm16k_mono(&wav).unwrap();
        let after = super::super::decode_to_pcm16k_mono(replace_wav(&wav).unwrap()).unwrap();
        assert!(before == after);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_wav_file_that_cannot_be_read_stays() {
        let dir = folder("broken");
        let wav = dir.join("r.wav");
        write_wav_file(&wav, 1, &sound(10_000));
        let whole = std::fs::read(&wav).unwrap();
        std::fs::write(&wav, &whole[..whole.len() - 999]).unwrap();
        assert!(replace_wav(&wav).is_err());
        assert_eq!(std::fs::read(&wav).unwrap().len(), whole.len() - 999);
        // Without any sound there is nothing to save either.
        write_wav_file(&wav, 1, &[]);
        assert!(replace_wav(&wav).is_err());
        assert!(wav.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_flac_file_without_its_end_is_an_error() {
        let dir = folder("cut");
        let wav = dir.join("r.wav");
        write_wav_file(&wav, 1, &sound(40_000));
        let flac = replace_wav(&wav).unwrap();
        let whole = std::fs::read(&flac).unwrap();
        // Here and there in the last blocks. Every length from 1 to 11,999 was tried once.
        for cut in (1..12_000).step_by(97) {
            std::fs::write(&flac, &whole[..whole.len() - cut]).unwrap();
            assert!(write_wav(&flac, &wav).is_err(), "{cut} bytes less");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_that_is_not_used_goes_away() {
        let dir = folder("unused");
        let wav = dir.join("r.wav");
        write_wav_file(&wav, 1, &sound(10_000));
        let files = || std::fs::read_dir(&dir).unwrap().count();
        let copy = copy_of(&wav).unwrap();
        assert_eq!(files(), 2);
        drop(copy);
        assert_eq!(files(), 1);

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let cancelled = {
            let _scope = crate::cancel::scope(stop);
            copy_of(&wav)
        };
        assert!(matches!(cancelled, Err(CoreError::Cancelled)));
        assert_eq!(files(), 1);

        // The user deleted the audio while the copy was made.
        let copy = copy_of(&wav).unwrap();
        std::fs::remove_file(&wav).unwrap();
        assert!(copy.take_the_place().is_err());
        assert_eq!(files(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn files_that_differ_are_noticed() {
        let dir = folder("differ");
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        let mut samples = sound(200_000);
        write_wav_file(&a, 1, &samples);
        write_wav_file(&b, 1, &samples[..199_999]);
        assert!(same_samples(&a, &a, &(0..0)).is_ok());
        assert!(same_samples(&a, &b, &(0..0)).is_err());
        assert!(same_samples(&b, &a, &(0..0)).is_err());
        samples[150_000] ^= 1;
        write_wav_file(&b, 1, &samples);
        assert!(same_samples(&a, &b, &(0..0)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
