//! Keep only the sound of a video.
//!
//! AAC, which nearly every MP4 and MOV file has, moves into an M4A file as it is: nothing is encoded again, and
//! playback can still jump to a place. Other sound becomes a WAV file.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecParameters, CODEC_TYPE_AAC};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatReader, Packet};

use crate::error::{CoreError, Result};

/// Packets that stand together in the M4A file, about a second.
const CHUNK: usize = 50;

fn io(e: std::io::Error) -> CoreError {
    CoreError::Io(e.to_string())
}

/// Write the sound of `video` as `stem` with the ending .m4a or .wav. With several sound tracks it is the first
/// one that can be read. `None` if there is none.
pub fn keep_sound(video: &Path, stem: &Path) -> Result<Option<PathBuf>> {
    let mut format = super::open_format(video)?;
    let Ok(track) = super::sound_track(format.as_ref()) else {
        return Ok(None);
    };
    let (id, params) = (track.id, track.codec_params.clone());
    let as_it_is = params.codec == CODEC_TYPE_AAC && params.extra_data.is_some();
    let out = stem.with_extension(if as_it_is { "m4a" } else { "wav" });
    let written = match as_it_is {
        true => write_m4a(format.as_mut(), id, &params, &out),
        false => write_wav(format.as_mut(), id, &params, &out),
    };
    match written {
        Ok(true) => Ok(Some(out)),
        other => {
            let _ = std::fs::remove_file(&out);
            other.map(|_| None)
        }
    }
}

/// The next packet of track `id`, without those of the picture. `None` at the end.
fn next_packet(format: &mut dyn FormatReader, id: u32) -> Result<Option<Packet>> {
    loop {
        match format.next_packet() {
            Ok(packet) if packet.track_id() == id => return Ok(Some(packet)),
            Ok(_) => {}
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Ok(None)
            }
            Err(e) => return Err(CoreError::Audio(format!("read video: {e}"))),
        }
    }
}

/// False if the track is empty.
fn write_wav(
    format: &mut dyn FormatReader,
    id: u32,
    params: &CodecParameters,
    out: &Path,
) -> Result<bool> {
    let wav_error = |e: hound::Error| CoreError::Audio(format!("write wav: {e}"));
    let mut decoder = symphonia::default::get_codecs()
        .make(params, &Default::default())
        .map_err(|e| CoreError::Audio(format!("make decoder: {e}")))?;
    let mut wav = None;
    while let Some(packet) = next_packet(format, id)? {
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // Skip damaged packets, as the transcription does.
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(CoreError::Audio(format!("decode: {e}"))),
        };
        let spec = *decoded.spec();
        if wav.is_none() {
            let spec = hound::WavSpec {
                channels: spec.channels.count() as u16,
                sample_rate: spec.rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            wav = Some(hound::WavWriter::create(out, spec).map_err(wav_error)?);
        }
        let mut samples = SampleBuffer::<i16>::new(decoded.capacity() as u64, spec);
        samples.copy_interleaved_ref(decoded);
        for sample in samples.samples() {
            wav.as_mut()
                .map_or(Ok(()), |wav| wav.write_sample(*sample))
                .map_err(wav_error)?;
        }
    }
    let Some(wav) = wav else { return Ok(false) };
    let any = wav.len() > 0;
    wav.finalize().map_err(wav_error)?;
    Ok(any)
}

/// False if the track is empty.
fn write_m4a(
    format: &mut dyn FormatReader,
    id: u32,
    params: &CodecParameters,
    out: &Path,
) -> Result<bool> {
    let mut file = BufWriter::new(File::create(out).map_err(io)?);
    let start = atom(b"ftyp", &[b"M4A \0\0\0\0M4A mp42isom"]);
    file.write_all(&start).map_err(io)?;
    // A 64-bit length, written at the end.
    file.write_all(b"\0\0\0\x01mdat\0\0\0\0\0\0\0\0")
        .map_err(io)?;
    let mut packets: Vec<(u32, u32)> = Vec::new();
    let mut length = 16;
    while let Some(packet) = next_packet(format, id)? {
        file.write_all(&packet.data).map_err(io)?;
        length += packet.data.len() as u64;
        packets.push((packet.data.len() as u32, packet.dur as u32));
    }
    file.write_all(&index(params, &packets, start.len() as u64 + 16))
        .map_err(io)?;
    file.seek(SeekFrom::Start(start.len() as u64 + 8))
        .map_err(io)?;
    file.write_all(&length.to_be_bytes()).map_err(io)?;
    file.flush().map_err(io)?;
    Ok(!packets.is_empty())
}

/// One box of an MP4 file (ISO/IEC 14496-12).
fn atom(name: &[u8; 4], content: &[&[u8]]) -> Vec<u8> {
    let content = content.concat();
    let mut all = (content.len() as u32 + 8).to_be_bytes().to_vec();
    all.extend(name);
    all.extend(content);
    all
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// The box that says where each packet is, how long it plays and how it is encoded.
fn index(params: &CodecParameters, packets: &[(u32, u32)], first: u64) -> Vec<u8> {
    let rate = params.sample_rate.unwrap_or_default();
    // Ticks per second, as in the video.
    let scale = params.time_base.map_or(rate, |base| base.denom);
    let channels = params.channels.map_or(2, |c| c.count()) as u32;
    let ticks: u64 = packets.iter().map(|(_, ticks)| u64::from(*ticks)).sum();
    let long = |ticks: u64| ticks.to_be_bytes();

    // How long the packets play, as runs of the same length.
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for (_, ticks) in packets {
        match runs.last_mut() {
            Some((count, same)) if same == ticks => *count += 1,
            _ => runs.push((1, *ticks)),
        }
    }
    let runs: Vec<u32> = runs.into_iter().flat_map(|(n, ticks)| [n, ticks]).collect();
    let sizes: Vec<u32> = packets.iter().map(|(size, _)| *size).collect();

    // Where the chunks start, and how many packets they have: all the same, but perhaps not the last.
    let mut at = first;
    let mut starts = Vec::new();
    for chunk in sizes.chunks(CHUNK) {
        starts.extend(at.to_be_bytes());
        at += chunk.iter().map(|size| u64::from(*size)).sum::<u64>();
    }
    let chunks = sizes.len().div_ceil(CHUNK) as u32;
    let mut in_chunks = vec![1, CHUNK.min(sizes.len()) as u32, 1];
    if chunks > 1 && !sizes.len().is_multiple_of(CHUNK) {
        in_chunks.extend([chunks, (sizes.len() % CHUNK) as u32, 1]);
    }

    let table = atom(
        b"stbl",
        &[
            &atom(
                b"stsd",
                &[&words(&[0, 1]), &aac_entry(params, channels, rate)],
            ),
            &atom(
                b"stts",
                &[&words(&[0, runs.len() as u32 / 2]), &words(&runs)],
            ),
            &atom(
                b"stsc",
                &[&words(&[0, in_chunks.len() as u32 / 3]), &words(&in_chunks)],
            ),
            &atom(
                b"stsz",
                &[&words(&[0, 0, sizes.len() as u32]), &words(&sizes)],
            ),
            &atom(b"co64", &[&words(&[0, chunks]), &starts]),
        ],
    );
    let here = atom(b"dref", &[&words(&[0, 1]), &atom(b"url ", &[&words(&[1])])]);
    let media = atom(
        b"minf",
        &[
            &atom(b"smhd", &[&words(&[0, 0])]),
            &atom(b"dinf", &[&here]),
            &table,
        ],
    );
    // Version 1 has 64-bit times. 0x55c4 is "und", no language.
    let version_1 = [words(&[1 << 24]), vec![0; 16]].concat();
    let matrix = words(&[0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000]);
    let track = atom(
        b"trak",
        &[
            &atom(
                b"tkhd",
                &[
                    // Switched on, part of the presentation, track 1.
                    &words(&[(1 << 24) | 3]),
                    &[0; 16],
                    &words(&[1, 0]),
                    &long(ticks),
                    &words(&[0, 0, 0, 0x0100_0000]),
                    &matrix,
                    &words(&[0, 0]),
                ],
            ),
            &atom(
                b"mdia",
                &[
                    &atom(
                        b"mdhd",
                        &[
                            &version_1,
                            &words(&[scale]),
                            &long(ticks),
                            &words(&[0x55c4_0000]),
                        ],
                    ),
                    &atom(b"hdlr", &[&words(&[0, 0]), b"soun", &[0; 13]]),
                    &media,
                ],
            ),
        ],
    );
    let movie = atom(
        b"mvhd",
        &[
            &version_1,
            &words(&[scale]),
            &long(ticks),
            &words(&[0x1_0000, 0x0100_0000, 0, 0]),
            &matrix,
            &[0; 24],
            &words(&[2]),
        ],
    );
    atom(b"moov", &[&movie, &track])
}

/// How the packets are encoded (ISO/IEC 14496-14).
fn aac_entry(params: &CodecParameters, channels: u32, rate: u32) -> Vec<u8> {
    let part = |tag: u8, content: &[&[u8]]| {
        let content = content.concat();
        // The long form of the length, which every reader knows.
        let mut all = vec![tag, 0x80, 0x80, 0x80, content.len() as u8];
        all.extend(content);
        all
    };
    let settings = part(5, &[params.extra_data.as_deref().unwrap_or_default()]);
    // 0x40: MPEG-4 audio. 0x15: a stream of sound. Buffer size and bit rates are not known.
    let decoder = part(4, &[&[0x40, 0x15], &[0; 11], &settings]);
    let stream = part(3, &[&[0; 3], &decoder, &part(6, &[&[2]])]);
    atom(
        b"mp4a",
        &[
            &words(&[0, 1, 0, 0, (channels << 16) | 16, 0]),
            // 16.16 bits. A rate that does not fit is in the settings only.
            &words(&[if rate <= 0xffff { rate << 16 } else { 0 }]),
            &atom(b"esds", &[&words(&[0]), &stream]),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::decode_to_pcm16k_mono;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mojiroku-video-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn packets(path: &Path) -> Vec<(u64, u64, Box<[u8]>)> {
        let mut format = crate::audio::open_format(path).unwrap();
        let id = crate::audio::sound_track(format.as_ref()).unwrap().id;
        let mut all = Vec::new();
        while let Some(p) = next_packet(format.as_mut(), id).unwrap() {
            all.push((p.ts, p.dur, p.data));
        }
        all
    }

    /// Made with `ffmpeg -f lavfi -i testsrc -f lavfi -i sine=440`: the picture is the first track.
    #[test]
    fn the_sound_of_a_video_stays_as_it_is() {
        let dir = folder("sound");
        for (name, kept) in [
            // Nothing here decodes the first of its two sound tracks.
            ("video-opus-aac.mp4", "a.m4a"),
            ("video-aac.mp4", "a.m4a"),
            ("video-pcm.mov", "a.wav"),
        ] {
            let video = fixture(name);
            let out = keep_sound(&video, &dir.join("a")).unwrap().unwrap();
            assert_eq!(out, dir.join(kept));
            let sound = decode_to_pcm16k_mono(&out).unwrap();
            assert!(sound == decode_to_pcm16k_mono(&video).unwrap(), "{name}");
            assert!(sound.len() > 15_000 && sound.iter().any(|s| s.abs() > 0.05));
        }
        // Bytes and times. There are more packets than in one chunk.
        let same = packets(&dir.join("a.m4a"));
        assert!(same.len() > CHUNK && same == packets(&fixture("video-aac.mp4")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_video_without_sound_leaves_no_file() {
        let dir = folder("none");
        // The sound track gets the name of a codec that nobody knows.
        let video = std::fs::read(fixture("video-aac.mp4")).unwrap();
        let at = video.windows(4).rposition(|name| name == b"mp4a").unwrap();
        let mut unknown = video.clone();
        unknown[at..at + 4].copy_from_slice(b"zzzz");
        let path = dir.join("v.mp4");
        std::fs::write(&path, unknown).unwrap();
        assert_eq!(keep_sound(&path, &dir.join("a")).unwrap(), None);
        // Not a video at all.
        std::fs::write(&path, b"nothing").unwrap();
        assert!(keep_sound(&path, &dir.join("a")).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
