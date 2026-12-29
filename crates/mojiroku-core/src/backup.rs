//! A folder with a copy of the history and, if wanted, the audio, and recordings brought back from it
//! (ADR-0094).
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::audio::silence::changes;
use crate::error::{CoreError, Result};
use crate::store::{Backup, SqliteStore};
use crate::summarize::custom::CustomTemplate;

/// The files of a backup. Its database has the name that it has in the app.
const DB: &str = crate::app_data::DB_FILE;
const AUDIO: &str = "recordings";
const WORDS: &str = "terms-and-templates.json";
/// A name of an audio file starts with the id of its recording, a UUID.
const ID_LEN: usize = 36;
/// In the folder of the recordings, for audio that comes back. The app empties it at the start.
pub const INCOMING: &str = ".incoming";

/// What the user wrote for all recordings: it is not in the database.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Words {
    pub terms: Vec<String>,
    pub templates: Vec<CustomTemplate>,
    /// Some could not be read when the backup was made, so they are not in it.
    pub incomplete: bool,
}

/// What goes into a backup.
pub struct Source<'a> {
    pub store: &'a SqliteStore,
    /// The folder of the recordings, or `None` to leave the audio out.
    pub audio: Option<&'a Path>,
    /// Read when all else is copied, so that it fits the minutes made meanwhile.
    pub words: &'a dyn Fn() -> Result<Words>,
}

/// Hears how many bytes of how many are copied. `false` stops the work.
pub type Step<'a> = &'a mut dyn FnMut(u64, u64) -> bool;

pub(crate) fn cannot_write(e: io::Error) -> CoreError {
    CoreError::Io(format!("error.backup.write: {e}"))
}

pub(crate) fn cannot_read(e: io::Error) -> CoreError {
    CoreError::Io(format!("error.backup.read: {e}"))
}

/// A folder that goes away unless the work on it ends well.
struct Unfinished(PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// No track that `audio::flac` is still writing.
fn is_audio_of(name: &OsStr, id: &str) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix(id))
        .is_some_and(|rest| rest.starts_with(['.', '-']) && !rest.ends_with("-part"))
}

/// The audio of a recording: its file, or its tracks and the mix of them.
fn audio_of(folder: &Path, id: &str) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        // No link: it leads to another file.
        if is_audio_of(&entry.file_name(), id) && entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

/// The audio files of each recording with their sizes.
type Files = HashMap<String, Vec<(PathBuf, u64)>>;

/// Read once, because a folder on a network disk is slow. A file that goes away meanwhile is not there.
fn files_in(folder: &Path) -> io::Result<Files> {
    let mut files = Files::new();
    let entries = match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(files),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|name| name.get(..ID_LEN)) else {
            continue;
        };
        if !is_audio_of(&name, id) {
            continue;
        }
        match entry.metadata() {
            Ok(file) if file.is_file() => {
                let its = files.entry(id.to_string()).or_default();
                its.push((entry.path(), file.len()));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(files)
}

fn size_of(files: &Files, ids: &[String]) -> u64 {
    let files = ids.iter().filter_map(|id| files.get(id)).flatten();
    files.map(|(_, bytes)| bytes).sum()
}

/// Waits until the file is on the disk. macOS asks the drive itself for that, which some network disks refuse;
/// closing the file has to do there.
fn sync(file: &fs::File) -> io::Result<()> {
    // EINVAL, ENOTTY, ENOTSUP, EOPNOTSUPP
    const REFUSED: [i32; 4] = [22, 25, 45, 102];
    match file.sync_all() {
        Err(e)
            if cfg!(target_os = "macos")
                && e.raw_os_error().is_some_and(|n| REFUSED.contains(&n)) =>
        {
            Ok(())
        }
        done => done,
    }
}

/// Copies what is left of `from`. `each` hears of every part and can end the work.
pub(crate) fn copy_file(
    mut from: fs::File,
    to: &Path,
    mut each: impl FnMut(u64) -> Result<()>,
) -> Result<()> {
    // Not `fs::copy`: the copy of a read-only file would be read-only too.
    let mut to = fs::File::create_new(to).map_err(cannot_write)?;
    let mut part = vec![0; 1 << 20];
    loop {
        let n = from.read(&mut part).map_err(cannot_read)?;
        if n == 0 {
            break;
        }
        to.write_all(&part[..n]).map_err(cannot_write)?;
        each(n as u64)?;
    }
    sync(&to).map_err(cannot_write)
}

struct Copying<'a, 'b> {
    done: u64,
    total: u64,
    step: Step<'a>,
    to: &'b Path,
}

impl Copying<'_, '_> {
    /// `hold` keeps the files from being changed, but only until they are open: whoever waits for it may hold
    /// the database. An open file can be read to its end after it was deleted or replaced.
    /// Returns the files and how often each was silenced before.
    fn recording<G>(
        &mut self,
        paths: impl FnOnce() -> io::Result<Vec<PathBuf>>,
        hold: impl FnOnce() -> G,
    ) -> Result<Vec<(PathBuf, u64)>> {
        self.go_on()?;
        let mut files = Vec::new();
        let mut copied = Vec::new();
        {
            let _files = hold();
            for path in paths().map_err(cannot_read)? {
                copied.push((path.clone(), changes(&path)));
                let file = fs::File::open(&path).map_err(cannot_read)?;
                files.push((path, file));
            }
        }
        for (path, file) in files {
            let name = path.file_name().expect("a file in a folder has a name");
            copy_file(file, &self.to.join(name), |n| {
                self.done += n;
                self.go_on()
            })?;
        }
        Ok(copied)
    }

    fn go_on(&mut self) -> Result<()> {
        if (self.step)(self.done, self.total.max(self.done)) {
            Ok(())
        } else {
            Err(CoreError::Cancelled)
        }
    }
}

/// Gives a finished folder its name. A second one of a day gets a number.
fn finish(folder: &Path, place: &Path, name: &str) -> Result<PathBuf> {
    for n in 1..1000 {
        let to = match n {
            1 => place.join(name),
            n => place.join(format!("{name} ({n})")),
        };
        if fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        fs::rename(folder, &to).map_err(cannot_write)?;
        return Ok(to);
    }
    Err(cannot_write(io::ErrorKind::AlreadyExists.into()))
}

/// Makes the folder `name` in `place`. `scratch` is a place on this computer for a copy of the database. `hold`
/// keeps the files of a recording from being changed. Nothing is left of a backup that fails or is stopped.
pub fn make<G>(
    Source {
        store,
        audio,
        words,
    }: Source,
    place: &Path,
    name: &str,
    scratch: &Path,
    hold: impl Fn() -> G,
    step: Step,
) -> Result<PathBuf> {
    // It begins with a dot, so that nobody takes it for a backup.
    let folder = Unfinished(place.join(format!(".{name}-{}", uuid::Uuid::new_v4())));
    fs::create_dir(&folder.0).map_err(cannot_write)?;
    let to = folder.0.join(AUDIO);
    let mut copying = Copying {
        done: 0,
        total: 0,
        step,
        to: &to,
    };
    copying.go_on()?;
    let mut copied = HashMap::new();
    if let Some(from) = audio {
        fs::create_dir(&to).map_err(cannot_write)?;
        let ids: Vec<String> = store.list_recordings()?.into_iter().map(|r| r.id).collect();
        copying.total = size_of(&files_in(from).map_err(cannot_read)?, &ids);
        for id in ids {
            let files = copying.recording(|| audio_of(from, &id), &hold)?;
            copied.insert(id, files);
        }
    }
    loop {
        let removals = store.removals();
        // The database after the audio: what the user deleted while the audio was copied is not in it.
        // Made on this computer first: SQLite cannot lock its file on every network disk.
        let here = tempfile::tempdir_in(scratch).map_err(cannot_write)?;
        let db = here.path().join(DB);
        let ids = store
            .back_up(&db)
            .map_err(|e| CoreError::Io(format!("error.backup.write: {e}")))?;
        copy_file(
            fs::File::open(&db).map_err(cannot_read)?,
            &folder.0.join(DB),
            |_| copying.go_on(),
        )?;
        drop(here);
        if let Some(from) = audio {
            let forget = |id: &str| -> Result<()> {
                for file in audio_of(&to, id).map_err(cannot_read)? {
                    fs::remove_file(file).map_err(cannot_write)?;
                }
                Ok(())
            };
            for id in &ids {
                let as_it_was = |(file, n): &(PathBuf, u64)| file.is_file() && changes(file) == *n;
                if copied
                    .get(id)
                    .is_some_and(|files| files.iter().all(as_it_was))
                {
                    continue;
                }
                // Its audio was deleted meanwhile, a passage was taken out of it (ADR-0095), a track became a
                // FLAC file, or it is new.
                forget(id)?;
                let files = copying.recording(|| audio_of(from, id), &hold)?;
                copied.insert(id.clone(), files);
            }
            // Deleted meanwhile.
            for id in copied
                .extract_if(|id, _| !ids.contains(id))
                .map(|(id, _)| id)
            {
                forget(&id)?;
            }
        }
        // The lines of a passage that was removed since then are still in the copy.
        if store.removals() == removals {
            break;
        }
        fs::remove_file(folder.0.join(DB)).map_err(cannot_write)?;
    }
    let json = serde_json::to_vec_pretty(&words()?).map_err(|e| cannot_write(e.into()))?;
    let mut file = fs::File::create_new(folder.0.join(WORDS)).map_err(cannot_write)?;
    file.write_all(&json).map_err(cannot_write)?;
    sync(&file).map_err(cannot_write)?;
    // Windows does not rename a folder with an open file in it.
    drop(file);
    copying.go_on()?;
    finish(&folder.0, place, name)
}

/// A backup that the user chose, and what it has that is not here.
pub struct Found {
    backup: Backup,
    /// As they were when it was chosen. If the disk is taken out before the return, they are missed.
    audio: Files,
    /// The recordings that would come back.
    pub missing: Vec<String>,
    /// How many of them have no audio in the backup.
    pub without_audio: usize,
    /// All that it has. None if it was made before they went along.
    pub words: Words,
    /// They cannot be read. That must not keep the recordings from coming back.
    pub words_damaged: bool,
}

/// Looks into a folder from [`make`]. `scratch` is a place for a copy of its database.
pub fn open(folder: &Path, store: &SqliteStore, scratch: &Path) -> Result<Found> {
    let db = folder.join(DB);
    // A database in use has its latest changes in a second file. That is no backup, and it would come back old.
    let in_use = fs::metadata(folder.join(format!("{DB}-wal"))).is_ok_and(|wal| wal.len() > 0);
    if !db.is_file() || in_use {
        return Err(CoreError::Db("error.backup.unreadable".into()));
    }
    let audio = files_in(&folder.join(AUDIO)).map_err(cannot_read)?;
    let backup = SqliteStore::open_backup(&db, scratch)?;
    let missing = backup.missing_from(store)?;
    let words = match fs::read(folder.join(WORDS)) {
        Ok(json) => serde_json::from_slice(&json).ok(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Words::default()),
        Err(_) => None,
    };
    Ok(Found {
        words_damaged: words.is_none(),
        words: words.unwrap_or_default(),
        without_audio: missing.iter().filter(|id| !audio.contains_key(*id)).count(),
        missing,
        backup,
        audio,
    })
}

/// Brings the recordings back that are not here, with their audio if the backup has it. All of them or none.
pub fn restore(found: &Found, store: &SqliteStore, rec_dir: &Path, step: Step) -> Result<()> {
    let incoming = Unfinished(rec_dir.join(INCOMING));
    let _ = fs::remove_dir_all(&incoming.0);
    fs::create_dir_all(&incoming.0).map_err(cannot_write)?;
    let mut copying = Copying {
        done: 0,
        total: size_of(&found.audio, &found.missing),
        step,
        to: &incoming.0,
    };
    for id in &found.missing {
        let files = found.audio.get(id).into_iter().flatten();
        let paths = files.map(|(path, _)| path.clone()).collect();
        copying.recording(|| Ok(paths), || ())?;
    }
    copying.go_on()?;
    // The audio first: a recording without it would not get it with a second try.
    let mut moved = Vec::new();
    let done = (|| {
        for entry in fs::read_dir(&incoming.0).map_err(cannot_read)? {
            let entry = entry.map_err(cannot_read)?;
            let to = rec_dir.join(entry.file_name());
            // Left from a recording whose files could not be deleted. It has the same sound.
            if fs::symlink_metadata(&to).is_ok() {
                continue;
            }
            fs::rename(entry.path(), &to).map_err(cannot_write)?;
            moved.push(to);
        }
        store.restore(&found.backup, &found.missing)
    })();
    if done.is_err() {
        for file in moved {
            let _ = fs::remove_file(file);
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::{Recording, SourceType};

    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";

    struct App {
        dir: tempfile::TempDir,
        store: SqliteStore,
    }

    impl App {
        fn new(recordings: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            for folder in ["audio", "disk"] {
                fs::create_dir(dir.path().join(folder)).unwrap();
            }
            let app = App {
                store: SqliteStore::open(&dir.path().join("a.db")).unwrap(),
                dir,
            };
            for id in recordings {
                app.add(id);
            }
            app
        }
        fn add(&self, id: &str) {
            self.store
                .insert_recording_only(&Recording {
                    id: id.to_string(),
                    source_type: SourceType::Live,
                    title: None,
                    duration_ms: 0,
                    sample_rate: 16_000,
                    created_at: String::new(),
                })
                .unwrap();
            self.put(&format!("{id}.wav"), id);
            self.put(&format!("{id}-mic.flac"), "mic");
        }
        fn at(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }
        fn put(&self, name: &str, content: &str) {
            fs::write(self.at("audio").join(name), content).unwrap();
        }
        fn make(&self, step: Step) -> Result<PathBuf> {
            let audio = self.at("audio");
            make(
                Source {
                    store: &self.store,
                    audio: Some(&audio),
                    words: &|| Ok(words()),
                },
                &self.at("disk"),
                "mojiroku 2026-12-30",
                self.dir.path(),
                || (),
                step,
            )
        }
        fn count(&self) -> usize {
            self.store.list_recordings().unwrap().len()
        }
    }

    fn words() -> Words {
        Words {
            terms: vec!["文字録".into()],
            templates: vec![CustomTemplate {
                id: "custom:1".into(),
                name: "週次".into(),
                prompt: "決定事項だけ".into(),
            }],
            incomplete: true,
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn recordings_come_back_with_their_audio_on_another_computer() {
        let old = App::new(&[A, B]);
        old.put("33333333-3333-4333-8333-333333333333.wav", "not saved yet");
        old.put(&format!("{A}-system.flac-part"), "half");
        let mut steps = Vec::new();
        let folder = old
            .make(&mut |done, total| {
                steps.push((done, total));
                true
            })
            .unwrap();
        assert_eq!(names(&old.at("disk")), ["mojiroku 2026-12-30"]);
        assert_eq!(names(&folder), ["mojiroku.db", "recordings", WORDS]);
        assert_eq!(names(&folder.join(AUDIO)).len(), 4);
        assert_eq!(*steps.last().unwrap(), (78, 78));

        let new = App::new(&[B]);
        new.put(&format!("{B}.wav"), "changed here");
        fs::write(folder.join(AUDIO).join("notes.txt"), "of somebody").unwrap();
        let found = open(&folder, &new.store, new.dir.path()).unwrap();
        assert_eq!(
            (found.missing.as_slice(), found.without_audio),
            (&[A.to_string()][..], 0)
        );
        restore(&found, &new.store, &new.at("audio"), &mut |_, _| true).unwrap();
        assert_eq!(new.count(), 2);
        let audio = |name: String| fs::read_to_string(new.at("audio").join(name)).unwrap();
        assert_eq!(audio(format!("{A}.wav")), A);
        assert_eq!(audio(format!("{B}.wav")), "changed here");
        assert_eq!(names(&new.at("audio")).len(), 4);
        drop(found);
        assert_eq!(
            names(new.dir.path())
                .iter()
                .filter(|n| n.starts_with(".tmp"))
                .count(),
            0
        );

        // A second backup of the day does not touch the first one.
        old.make(&mut |_, _| true).unwrap();
        assert_eq!(
            names(&old.at("disk")),
            ["mojiroku 2026-12-30", "mojiroku 2026-12-30 (2)"]
        );
    }

    #[test]
    fn a_stopped_backup_leaves_nothing() {
        let app = App::new(&[A, B]);
        let mut steps = 0;
        let folder = app.make(&mut |_, _| {
            steps += 1;
            true
        });
        fs::remove_dir_all(folder.unwrap()).unwrap();
        // At each step, the last one too.
        for stop_at in 0..steps {
            let mut n = 0;
            let made = app.make(&mut |_, _| {
                n += 1;
                n <= stop_at
            });
            assert!(matches!(made, Err(CoreError::Cancelled)), "{stop_at}");
            assert!(names(&app.at("disk")).is_empty());
        }
        let gone = make(
            Source {
                store: &app.store,
                audio: None,
                words: &|| Ok(words()),
            },
            &app.at("gone"),
            "x",
            app.dir.path(),
            || (),
            &mut |_, _| true,
        );
        assert!(gone.unwrap_err().to_string().contains("error.backup.write"));
    }

    #[test]
    fn a_stopped_or_failed_return_leaves_nothing() {
        let old = App::new(&[A, B]);
        let folder = old.make(&mut |_, _| true).unwrap();
        let new = App::new(&[]);
        let found = open(&folder, &new.store, new.dir.path()).unwrap();
        let mut n = 0;
        let stopped = restore(&found, &new.store, &new.at("audio"), &mut |_, _| {
            n += 1;
            n < 3
        });
        assert!(matches!(stopped, Err(CoreError::Cancelled)));
        assert!(names(&new.at("audio")).is_empty());
        assert_eq!(new.count(), 0);
        // The database refuses after the audio came.
        let db = rusqlite::Connection::open(new.at("a.db")).unwrap();
        db.execute_batch(
            "CREATE TRIGGER t BEFORE INSERT ON recordings BEGIN SELECT RAISE(FAIL, 'full'); END;",
        )
        .unwrap();
        assert!(restore(&found, &new.store, &new.at("audio"), &mut |_, _| true).is_err());
        assert!(names(&new.at("audio")).is_empty());
        db.execute_batch("DROP TRIGGER t;").unwrap();
        restore(&found, &new.store, &new.at("audio"), &mut |_, _| true).unwrap();
        assert_eq!((new.count(), names(&new.at("audio")).len()), (2, 4));
    }

    #[test]
    fn a_backup_without_audio_brings_the_rest_back() {
        let old = App::new(&[A]);
        let folder = make(
            Source {
                store: &old.store,
                audio: None,
                words: &|| Ok(words()),
            },
            &old.at("disk"),
            "x",
            old.dir.path(),
            || (),
            &mut |_, _| true,
        )
        .unwrap();
        assert_eq!(names(&folder), ["mojiroku.db", WORDS]);
        let new = App::new(&[]);
        let found = open(&folder, &new.store, new.dir.path()).unwrap();
        assert_eq!((found.missing.len(), found.without_audio), (1, 1));
        assert_eq!(found.words, words());
        // One that is damaged or was made before does not keep the recordings from coming back.
        fs::write(folder.join(WORDS), "{").unwrap();
        let damaged = open(&folder, &new.store, new.dir.path()).unwrap();
        assert_eq!(
            (damaged.missing.len(), damaged.words, damaged.words_damaged),
            (1, Words::default(), true)
        );
        fs::remove_file(folder.join(WORDS)).unwrap();
        let old = open(&folder, &new.store, new.dir.path()).unwrap();
        assert_eq!((old.missing.len(), old.words_damaged), (1, false));
        // Also without audio it can be stopped.
        let stopped = restore(&found, &new.store, &new.at("audio"), &mut |_, _| false);
        assert!(matches!(stopped, Err(CoreError::Cancelled)));
        assert_eq!(new.count(), 0);
        restore(&found, &new.store, &new.at("audio"), &mut |_, _| true).unwrap();
        assert_eq!(new.count(), 1);
        assert!(names(&new.at("audio")).is_empty());
    }

    #[test]
    fn what_changes_during_the_copy_is_taken_as_it_is_at_the_end() {
        const C: &str = "33333333-3333-4333-8333-333333333333";
        let app = App::new(&[A, B]);
        let mut n = 0;
        let folder = app
            .make(&mut |_, _| {
                n += 1;
                if n == 2 {
                    // The files are not held while they are copied, or this would wait for ever.
                    app.store.delete_recording(A).unwrap();
                    app.store.delete_recording(B).unwrap();
                    for name in names(&app.at("audio")) {
                        fs::remove_file(app.at("audio").join(name)).unwrap();
                    }
                    app.add(C);
                }
                true
            })
            .unwrap();
        assert_eq!(
            names(&folder.join(AUDIO)),
            [format!("{C}-mic.flac"), format!("{C}.wav")]
        );
        let found = open(&folder, &App::new(&[]).store, app.dir.path()).unwrap();
        assert_eq!(found.missing, [C]);
    }

    #[test]
    fn audio_deleted_on_its_own_during_the_copy_is_not_in_the_backup() {
        let app = App::new(&[A, B]);
        let mut last = false;
        let folder = app
            .make(&mut |done, total| {
                if done == total && total > 0 && !last {
                    last = true;
                    for name in names(&app.at("audio")) {
                        if name.starts_with(A) {
                            fs::remove_file(app.at("audio").join(name)).unwrap();
                        }
                    }
                }
                true
            })
            .unwrap();
        assert!(names(&folder.join(AUDIO)).iter().all(|n| n.starts_with(B)));
        let found = open(&folder, &App::new(&[]).store, app.dir.path()).unwrap();
        assert_eq!((found.missing.len(), found.without_audio), (2, 1));
    }

    #[test]
    fn a_disk_taken_out_before_the_return_brings_nothing_back() {
        let old = App::new(&[A]);
        let folder = old.make(&mut |_, _| true).unwrap();
        let new = App::new(&[]);
        let found = open(&folder, &new.store, new.dir.path()).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let e = restore(&found, &new.store, &new.at("audio"), &mut |_, _| true).unwrap_err();
        assert!(e.to_string().contains("error.backup.read"));
        assert_eq!(new.count(), 0);
    }

    #[test]
    fn lines_removed_while_the_database_is_copied_are_not_in_the_backup() {
        use crate::schemas::{Segment, Transcript};
        const C: &str = "33333333-3333-4333-8333-333333333333";
        let line = |idx: u32, text: &str| Segment {
            idx,
            start_ms: u64::from(idx) * 1_000,
            end_ms: u64::from(idx) * 1_000 + 1_000,
            text: text.into(),
            speaker_id: None,
        };
        let lines = || Transcript {
            language: None,
            segments: vec![line(0, "stays"), line(1, "zebrafinch")],
        };
        let mut steps = 0;
        // At each step once, also the last one.
        for at in 1.. {
            let app = App::new(&[A]);
            let recording = Recording {
                id: C.into(),
                source_type: SourceType::Live,
                title: None,
                duration_ms: 2_000,
                sample_rate: 16_000,
                created_at: String::new(),
            };
            app.store.save_recording(&recording, &lines(), &[]).unwrap();
            let mut n = 0;
            let folder = app
                .make(&mut |_, _| {
                    n += 1;
                    if n == at {
                        app.store
                            .remove_passage(C, 1_000..2_000, 1, || Ok(()))
                            .unwrap();
                    }
                    true
                })
                .unwrap();
            if n < at {
                break;
            }
            steps += 1;
            // After the last look at the count the backup is from before the removal.
            let db = fs::read(folder.join(DB)).unwrap();
            let left = db.windows(10).any(|w| w == b"zebrafinch");
            assert_eq!(left, n == at, "{at} of {n}");
        }
        assert!(steps > 3);
    }

    #[test]
    fn a_track_that_became_smaller_during_the_copy_is_in_the_backup_once() {
        let app = App::new(&[A]);
        let (wav, flac) = (format!("{A}-system.wav"), format!("{A}-system.flac"));
        app.put(&wav, "large");
        let mut last = false;
        let folder = app
            .make(&mut |done, total| {
                if done == total && total > 0 && !last {
                    last = true;
                    fs::remove_file(app.at("audio").join(&wav)).unwrap();
                    app.put(&flac, "small");
                }
                true
            })
            .unwrap();
        let names = names(&folder.join(AUDIO));
        assert!(names.contains(&flac) && !names.contains(&wav), "{names:?}");
    }

    #[test]
    fn a_passage_taken_out_during_the_copy_is_not_in_the_backup() {
        use crate::audio::silence::{prepare, Passage};
        let app = App::new(&[A, B]);
        let file = app.at("audio").join(format!("{A}.wav"));
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 1000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(&file, spec).unwrap();
        for _ in 0..100 {
            wav.write_sample(7i16).unwrap();
        }
        wav.finalize().unwrap();
        let mut n = 0;
        let folder = app
            .make(&mut |_, _| {
                n += 1;
                if n == 4 {
                    let passage = Passage {
                        file: file.clone(),
                        ms: 0..50,
                    };
                    prepare(&[passage])
                        .unwrap()
                        .apply(&Default::default())
                        .unwrap();
                }
                true
            })
            .unwrap();
        assert_eq!(names(&folder.join(AUDIO)).len(), 4);
        let copy = folder.join(AUDIO).join(format!("{A}.wav"));
        assert_eq!(fs::read(&copy).unwrap(), fs::read(&file).unwrap());
        let samples = hound::WavReader::open(&copy).unwrap().into_samples::<i16>();
        assert_eq!(samples.filter(|s| *s.as_ref().unwrap() == 0).count(), 50);
    }

    #[test]
    fn another_folder_is_refused() {
        let app = App::new(&[A]);
        let folder = app.make(&mut |_, _| true).unwrap();
        fs::write(folder.join("mojiroku.db-wal"), "").unwrap();
        assert!(open(&folder, &app.store, app.dir.path()).is_ok());
        fs::write(folder.join("mojiroku.db-wal"), "newer").unwrap();
        let e = open(&folder, &app.store, app.dir.path()).err().unwrap();
        assert!(e.to_string().ends_with("error.backup.unreadable"));
        let e = open(&app.at("disk"), &app.store, app.dir.path())
            .err()
            .unwrap();
        assert!(e.to_string().ends_with("error.backup.unreadable"));
    }
}
