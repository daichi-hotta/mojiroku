//! The space that saved audio takes, and deleting only the audio of a recording (Issue #626).

use super::history::{belongs_to_recording, is_recording_id};
use super::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tauri::State;

#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecordingAudio {
    recording_id: String,
    bytes: u64,
}

/// The bytes of each saved recording that still has audio, the largest first. Files of a
/// recording that is being made are not in the database yet, so they are not counted.
#[tauri::command(async)]
pub(crate) fn list_recording_audio(
    app: AppHandle,
    store: State<'_, SqliteStore>,
) -> Result<Vec<RecordingAudio>, String> {
    let recordings = store.list_recordings().map_err(core_err)?;
    let known = recordings.into_iter().map(|r| r.id).collect();
    audio_sizes(&resolve_recordings_dir(&app)?, &known)
}

/// Delete the audio of a recording and keep its transcript and minutes. Returns the bytes freed.
#[tauri::command(async)]
pub(crate) fn delete_recording_audio(
    app: AppHandle,
    store: State<'_, SqliteStore>,
    id: String,
) -> Result<u64, String> {
    if !is_recording_id(&id) {
        return Err("error.recording.not_found".to_string());
    }
    let rec_dir = resolve_recordings_dir(&app)?;
    store
        .with_unused_audio(&id, || delete_audio(&rec_dir, &id))
        .map_err(core_err)?
}

/// One of the two separate tracks of a meeting.
#[derive(Clone, Copy)]
pub(crate) enum Track {
    Mic,
    System,
}

impl Track {
    pub(crate) const ALL: [Self; 2] = [Self::Mic, Self::System];

    /// What the file name has after the id. The recording is a WAV file; a smaller FLAC file with
    /// the same samples takes its place later (ADR-0090).
    pub(crate) fn file_name(self, id: &str, extension: &str) -> String {
        let track = match self {
            Self::Mic => "mic",
            Self::System => "system",
        };
        format!("{id}-{track}.{extension}")
    }
}

/// The file of a track. While both exist, the WAV file counts: it goes last.
pub(crate) fn track(rec_dir: &Path, id: &str, which: Track) -> Option<PathBuf> {
    ["wav", "flac"]
        .map(|extension| rec_dir.join(which.file_name(id, extension)))
        .into_iter()
        .find(|path| path.is_file())
}

/// Copies of tracks that a crash left. At the start nothing writes one.
pub(crate) fn remove_unfinished(rec_dir: &Path) {
    for entry in entries(rec_dir).unwrap_or_default() {
        let name = entry.file_name();
        let ours = |name: &str| {
            [".flac-part", ".cut-part"]
                .iter()
                .any(|end| name.ends_with(end))
                && name.get(..36).is_some_and(is_recording_id)
        };
        if name.to_str().is_some_and(ours) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The files in the folder; none when there is no folder yet.
pub(crate) fn entries(rec_dir: &Path) -> Result<Vec<std::fs::DirEntry>, String> {
    match std::fs::read_dir(rec_dir).and_then(|entries| entries.collect()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        entries => entries.map_err(|e| format!("error.recording.audio_read: {e}")),
    }
}

fn audio_sizes(rec_dir: &Path, known: &HashSet<String>) -> Result<Vec<RecordingAudio>, String> {
    let mut sizes: HashMap<String, u64> = HashMap::new();
    for entry in entries(rec_dir)? {
        let name = entry.file_name();
        // A name starts with the id, a UUID of 36 characters.
        let Some((name, id)) = name.to_str().and_then(|n| Some((n, n.get(..36)?))) else {
            continue;
        };
        let Ok(file) = entry.metadata() else { continue };
        if file.is_file() && known.contains(id) && belongs_to_recording(name, id) {
            *sizes.entry(id.to_string()).or_default() += file.len();
        }
    }
    let mut sizes: Vec<_> = sizes
        .into_iter()
        .map(|(recording_id, bytes)| RecordingAudio {
            recording_id,
            bytes,
        })
        .collect();
    sizes.sort_by(|a, b| (b.bytes, &a.recording_id).cmp(&(a.bytes, &b.recording_id)));
    Ok(sizes)
}

/// Held while audio is deleted and while a track takes the place of another, so that no file comes
/// back after its recording was deleted.
pub(crate) fn change_files() -> std::sync::MutexGuard<'static, ()> {
    static FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    FILES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Delete every file it can. What is left gives an error, and a second call tries it again.
pub(super) fn delete_audio(rec_dir: &Path, id: &str) -> Result<u64, String> {
    let _files = change_files();
    let mut freed = 0;
    let mut failed = None;
    for entry in entries(rec_dir)? {
        let name = entry.file_name();
        if !name.to_str().is_some_and(|n| belongs_to_recording(n, id)) {
            continue;
        }
        let bytes = entry.metadata().map_or(0, |file| file.len());
        match std::fs::remove_file(entry.path()) {
            Ok(()) => freed += bytes,
            // A copy of a track that was not finished went away by itself.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) => Err(format!("error.recording.audio_delete: {e}")),
        None => Ok(freed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEETING: &str = "11111111-1111-4111-8111-111111111111";
    const IMPORTED: &str = "11111111-1111-4111-8111-222222222222";
    const UNKNOWN: &str = "33333333-3333-4333-8333-333333333333";

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mojiroku-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, bytes) in [
            (format!("{MEETING}.wav"), 10),
            (format!("{MEETING}-mic.wav"), 20),
            (format!("{MEETING}-system.wav"), 40),
            (format!("{IMPORTED}.m4a"), 100),
            (format!("{UNKNOWN}.wav"), 1000),
            ("notes.txt".to_string(), 1000),
        ] {
            std::fs::write(dir.join(file), vec![0; bytes]).unwrap();
        }
        dir
    }

    fn sizes(dir: &Path) -> Vec<(String, u64)> {
        let known = [MEETING, IMPORTED].map(String::from).into();
        let sizes = audio_sizes(dir, &known).unwrap();
        sizes
            .into_iter()
            .map(|a| (a.recording_id, a.bytes))
            .collect()
    }

    #[test]
    fn the_tracks_of_known_recordings_are_added_up() {
        let dir = folder("audio-sizes");
        let expected = [(IMPORTED.to_string(), 100), (MEETING.to_string(), 70)];
        assert_eq!(sizes(&dir), expected);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(sizes(&dir).is_empty());
    }

    #[test]
    fn only_the_audio_of_one_recording_is_deleted() {
        let dir = folder("audio-delete");
        assert_eq!(delete_audio(&dir, MEETING), Ok(70));
        assert_eq!(sizes(&dir), [(IMPORTED.to_string(), 100)]);
        assert!(dir.join(format!("{UNKNOWN}.wav")).exists());
        assert_eq!(delete_audio(&dir, MEETING), Ok(0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder in the place of a track cannot be deleted as a file.
    #[test]
    fn what_cannot_be_deleted_is_an_error_and_is_tried_again() {
        let dir = folder("audio-stuck");
        let stuck = dir.join(format!("{MEETING}-mic.wav"));
        std::fs::remove_file(&stuck).unwrap();
        std::fs::create_dir(&stuck).unwrap();
        let error = delete_audio(&dir, MEETING).unwrap_err();
        assert!(error.starts_with("error.recording.audio_delete"), "{error}");
        assert_eq!(sizes(&dir), [(IMPORTED.to_string(), 100)]);
        std::fs::remove_dir(&stuck).unwrap();
        std::fs::write(&stuck, [0; 20]).unwrap();
        assert_eq!(delete_audio(&dir, MEETING), Ok(20));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
