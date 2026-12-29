//! Turn a passage of a recording into silence (ADR-0095). Nothing moves, so every time in the recording
//! stays right.

use std::cell::Cell;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

use super::flac;
use crate::error::{CoreError, Result};

fn all_changes() -> MutexGuard<'static, HashMap<PathBuf, u64>> {
    static CHANGES: LazyLock<Mutex<HashMap<PathBuf, u64>>> = LazyLock::new(Mutex::default);
    CHANGES.lock().unwrap_or_else(|e| e.into_inner())
}

/// How often this file, or the WAV file that it was made from, was silenced since the start. A copy that was made before the last time is out of date.
/// Waits while a file is being silenced, so nobody takes the new number and still reads the old sound.
pub fn changes(file: &Path) -> u64 {
    all_changes().get(&sound(file)).copied().unwrap_or(0)
}

/// What the count belongs to. A track that became a FLAC file (ADR-0090) is still the same sound.
fn sound(file: &Path) -> PathBuf {
    file.with_extension("")
}

/// A file of a recording and the passage in the time of that file.
pub struct Passage {
    pub file: PathBuf,
    pub ms: Range<u64>,
}

/// Files that are ready to be silenced. Dropped before that, nothing has changed.
pub struct Prepared {
    wavs: Vec<(PathBuf, Range<u64>)>,
    flacs: Vec<Part>,
}

/// A FLAC file with the silence in it, beside the one whose place it takes.
struct Part {
    flac: PathBuf,
    part: PathBuf,
    /// `changes` before the first sample was read.
    changes: u64,
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.part);
    }
}

/// Do the slow part: write each FLAC file anew. A WAV file is only looked at. Anything but 16-bit WAV and FLAC
/// is an error. `Cancelled` when a file went away or was silenced elsewhere meanwhile.
pub fn prepare(passages: &[Passage]) -> Result<Prepared> {
    let before: Vec<u64> = passages.iter().map(|p| changes(&p.file)).collect();
    prepare_all(passages).map_err(|e| {
        let mut files = passages.iter().map(|p| &p.file).zip(before);
        match files.any(|(file, n)| !file.is_file() || changes(file) != n) {
            true => CoreError::Cancelled,
            false => e,
        }
    })
}

fn prepare_all(passages: &[Passage]) -> Result<Prepared> {
    let mut prepared = Prepared {
        wavs: Vec::new(),
        flacs: Vec::new(),
    };
    for Passage { file, ms } in passages {
        let rate = flac::Pcm16Reader::open(file)?.sample_rate;
        // Whole frames outwards, so that nothing is left at the ends.
        let frames = ms.start * u64::from(rate) / 1000..(ms.end * u64::from(rate)).div_ceil(1000);
        if file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            prepared.wavs.push((file.clone(), frames));
            continue;
        }
        let part = Part {
            flac: file.clone(),
            // A name of its own: two removals can be prepared at once, and the first one that is ready wins.
            part: file.with_extension(format!("{}.cut-part", uuid::Uuid::new_v4())),
            changes: changes(file),
        };
        flac::encode(file, &part.part, &frames)?;
        flac::same_samples(file, &part.part, &frames)?;
        prepared.flacs.push(part);
    }
    Ok(prepared)
}

impl Prepared {
    /// Silence all files. After an error some may be silent already, and doing it again finishes the rest.
    /// `Cancelled` when a file is gone or was silenced elsewhere since `prepare`. `begun` is set as soon as the
    /// sound of a file is changed for good.
    pub fn apply(self, begun: &Cell<bool>) -> Result<()> {
        let files = self.wavs.iter().map(|(wav, _)| wav);
        let mut files = files.chain(self.flacs.iter().map(|part| &part.flac));
        let mut counts = all_changes();
        let old =
            |part: &Part| part.changes != counts.get(&sound(&part.flac)).copied().unwrap_or(0);
        if files.any(|file| !file.is_file()) || self.flacs.iter().any(old) {
            return Err(CoreError::Cancelled);
        }
        for (wav, frames) in &self.wavs {
            // Also when it fails halfway: a copy that is being made may hold the old samples.
            *counts.entry(sound(wav)).or_default() += 1;
            silence_wav(wav, frames, begun)?;
        }
        for part in &self.flacs {
            make_writable(&part.flac)?;
            *counts.entry(sound(&part.flac)).or_default() += 1;
            std::fs::rename(&part.part, &part.flac).map_err(io)?;
            begun.set(true);
        }
        Ok(())
    }
}

fn io(e: std::io::Error) -> CoreError {
    CoreError::Io(e.to_string())
}

/// An imported file is read-only when its original was. On Windows such a file cannot be replaced either.
fn make_writable(path: &Path) -> Result<()> {
    let mut permissions = std::fs::metadata(path).map_err(io)?.permissions();
    if !permissions.readonly() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o200);
    }
    // Only on Unix would it let everybody write.
    #[cfg(not(unix))]
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(path, permissions).map_err(io)
}

/// Write zeros over the samples in place, which takes no time and no space.
fn silence_wav(path: &Path, frames: &Range<u64>, begun: &Cell<bool>) -> Result<()> {
    let wav = |e: hound::Error| CoreError::Audio(format!("open wav: {e}"));
    let reader =
        hound::WavReader::new(BufReader::new(File::open(path).map_err(io)?)).map_err(wav)?;
    let bytes = u64::from(reader.spec().channels) * 2;
    let length = u64::from(reader.duration());
    // The header has been read, so the samples begin here.
    let samples = reader.into_inner().stream_position().map_err(io)?;
    make_writable(path)?;
    let mut file = OpenOptions::new().write(true).open(path).map_err(io)?;
    // A program that wrote to a pipe can have left a length in the header that is far too large.
    let there = file.metadata().map_err(io)?.len().saturating_sub(samples) / bytes;
    let length = length.min(there);
    let (start, end) = (frames.start.min(length), frames.end.min(length));
    file.seek(SeekFrom::Start(samples + start * bytes))
        .map_err(io)?;
    let zeros = [0; 1 << 16];
    let mut left = end.saturating_sub(start) * bytes;
    while left > 0 {
        let now = left.min(zeros.len() as u64);
        begun.set(true);
        file.write_all(&zeros[..now as usize]).map_err(io)?;
        left -= now;
    }
    file.sync_all().map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 8_000;

    /// Loud everywhere, so that every sample that is silent was made so. Stereo.
    fn folder(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mojiroku-cut-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str| {
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut wav = hound::WavWriter::create(dir.join(name), spec).unwrap();
            for i in 0..RATE as i32 * 4 {
                wav.write_sample((100 + i % 999) as i16).unwrap();
            }
            wav.finalize().unwrap();
            dir.join(name)
        };
        let (wav, other) = (write("a.wav"), write("b.wav"));
        let flac = flac::copy_of(&other).unwrap().take_the_place().unwrap();
        (dir, wav, flac)
    }

    fn passage(file: &Path, ms: Range<u64>) -> Passage {
        Passage {
            file: file.to_path_buf(),
            ms,
        }
    }

    fn silent_frames(file: &Path) -> Vec<usize> {
        let mut reader = flac::Pcm16Reader::open(file).unwrap();
        let samples = reader.read(usize::MAX >> 8).unwrap();
        assert_eq!(samples.len(), RATE as usize * 4);
        let frames = samples.chunks(2).enumerate();
        frames
            .filter(|(_, s)| **s == [0, 0])
            .map(|(i, _)| i)
            .collect()
    }

    #[test]
    fn a_track_keeps_its_count_as_a_flac_file() {
        let (dir, wav, _) = folder("count");
        let before = changes(&wav);
        let flac = flac::copy_of(&wav).unwrap().take_the_place().unwrap();
        let prepared = prepare(&[passage(&flac, 0..500)]).unwrap();
        prepared.apply(&Cell::default()).unwrap();
        std::fs::remove_file(&flac).unwrap();
        // For an export that read the WAV file before all of this.
        assert_eq!(changes(&wav), before + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_passage_is_silent_in_both_formats_and_nothing_else() {
        let (dir, wav, flac) = folder("both");
        let ms = 500..1250;
        prepare(&[passage(&wav, ms.clone()), passage(&flac, ms)])
            .unwrap()
            .apply(&Cell::default())
            .unwrap();
        let expected: Vec<usize> = (4_000..10_000).collect();
        assert_eq!(silent_frames(&wav), expected);
        assert_eq!(silent_frames(&flac), expected);
        // Past the end there is nothing to silence.
        prepare(&[passage(&wav, 1_900..9_000), passage(&flac, 1_900..9_000)])
            .unwrap()
            .apply(&Cell::default())
            .unwrap();
        assert_eq!(silent_frames(&wav).len(), 6_800);
        assert_eq!(silent_frames(&flac).len(), 6_800);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_from_before_does_not_bring_the_passage_back() {
        let (dir, wav, flac) = folder("copy");
        let copy = flac::copy_of(&wav).unwrap();
        let late = prepare(&[passage(&flac, 0..100)]).unwrap();
        prepare(&[passage(&wav, 0..1_000), passage(&flac, 0..1_000)])
            .unwrap()
            .apply(&Cell::default())
            .unwrap();
        assert!(matches!(copy.take_the_place(), Err(CoreError::Cancelled)));
        assert!(matches!(
            late.apply(&Cell::default()),
            Err(CoreError::Cancelled)
        ));
        assert_eq!(silent_frames(&wav).len(), 8_000);
        assert_eq!(silent_frames(&flac).len(), 8_000);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_read_only_file_with_a_wrong_length_does_not_grow() {
        let (dir, wav, flac) = folder("header");
        let mut bytes = std::fs::read(&wav).unwrap();
        let at = bytes.windows(4).position(|w| w == b"data").unwrap() + 4;
        bytes[at..at + 4].copy_from_slice(&0x7fff_fff0_u32.to_le_bytes());
        std::fs::write(&wav, &bytes).unwrap();
        for file in [&wav, &flac] {
            let mut permissions = std::fs::metadata(file).unwrap().permissions();
            permissions.set_readonly(true);
            std::fs::set_permissions(file, permissions).unwrap();
        }
        let all = 1000..u64::from(u32::MAX);
        let passages = [passage(&wav, all.clone()), passage(&flac, all)];
        prepare(&passages).unwrap().apply(&Cell::default()).unwrap();
        let after = std::fs::read(&wav).unwrap();
        assert_eq!(after.len(), bytes.len());
        let samples = at + 4 + RATE as usize * 4;
        assert_eq!(after[..samples], bytes[..samples]);
        assert!(after[samples..].iter().all(|b| *b == 0));
        // Of two seconds.
        assert_eq!(silent_frames(&flac).len(), RATE as usize);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failure_halfway_says_that_some_sound_is_gone() {
        let (dir, wav, flac) = folder("half");
        let prepared = prepare(&[passage(&wav, 0..100), passage(&flac, 0..100)]).unwrap();
        // The new file cannot take the place of the old one, because it is gone.
        std::fs::remove_file(&prepared.flacs[0].part).unwrap();
        let begun = Cell::new(false);
        assert!(matches!(prepared.apply(&begun), Err(CoreError::Io(_))));
        assert!(begun.get());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_deleted_file_does_not_come_back() {
        let (dir, _, flac) = folder("deleted");
        let prepared = prepare(&[passage(&flac, 0..100)]).unwrap();
        std::fs::remove_file(&flac).unwrap();
        let begun = Cell::new(false);
        assert!(prepared.apply(&begun).is_err());
        assert!(!begun.get());
        assert!(!flac.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
