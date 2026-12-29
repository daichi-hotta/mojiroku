//! A folder with a copy of the history and, if wanted, the audio, and recordings brought back from it
//! (ADR-0094).
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::error::{CoreError, Result};
use crate::store::{Backup, SqliteStore};

/// The files of a backup. Its database has the name that it has in the app.
const DB: &str = crate::app_data::DB_FILE;
const AUDIO: &str = "recordings";
/// In the folder of the recordings, for audio that comes back. The app empties it at the start.
pub const INCOMING: &str = ".incoming";

/// Hears how many bytes of how many are copied. `false` stops the work.
pub type Step<'a> = &'a mut dyn FnMut(u64, u64) -> bool;

fn cannot_write(e: io::Error) -> CoreError {
    CoreError::Io(format!("error.backup.write: {e}"))
}

fn cannot_read(e: io::Error) -> CoreError {
    CoreError::Io(format!("error.backup.read: {e}"))
}

/// A folder that goes away unless the work on it ends well.
struct Unfinished(PathBuf);

impl Drop for Unfinished {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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
        let name = entry.file_name();
        let is_its = name
            .to_str()
            .and_then(|name| name.strip_prefix(id))
            .is_some_and(|rest| rest.starts_with(['.', '-']) && !rest.ends_with("-part"));
        // No track that `audio::flac` is still writing, and no link: it leads to another file.
        if is_its && entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn size_of(folder: &Path, ids: &[String]) -> io::Result<u64> {
    let mut sum = 0;
    for id in ids {
        for file in audio_of(folder, id)? {
            sum += fs::metadata(file)?.len();
        }
    }
    Ok(sum)
}

struct Copying<'a, 'b> {
    done: u64,
    total: u64,
    step: Step<'a>,
    from: &'b Path,
    to: &'b Path,
}

impl Copying<'_, '_> {
    fn recording(&mut self, id: &str) -> Result<()> {
        for file in audio_of(self.from, id).map_err(cannot_read)? {
            let name = file.file_name().expect("a file in a folder has a name");
            let mut from = fs::File::open(&file).map_err(cannot_read)?;
            let mut to = fs::File::create_new(self.to.join(name)).map_err(cannot_write)?;
            let mut part = vec![0; 1 << 20];
            loop {
                let n = from.read(&mut part).map_err(cannot_read)?;
                if n == 0 {
                    break;
                }
                to.write_all(&part[..n]).map_err(cannot_write)?;
                self.done += n as u64;
                if !(self.step)(self.done, self.total.max(self.done)) {
                    return Err(CoreError::Cancelled);
                }
            }
            to.sync_all().map_err(cannot_write)?;
        }
        Ok(())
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

/// Makes the folder `name` in `place`. `audio` is the folder of the recordings, or `None` to leave the audio
/// out. `hold` keeps the files of a recording from changing while they are copied. Nothing is left of a
/// backup that fails or is stopped.
pub fn make<G>(
    store: &SqliteStore,
    audio: Option<&Path>,
    place: &Path,
    name: &str,
    hold: impl Fn() -> G,
    step: Step,
) -> Result<PathBuf> {
    // It begins with a dot, so that nobody takes it for a backup.
    let folder = Unfinished(place.join(format!(".{name}-{}", uuid::Uuid::new_v4())));
    fs::create_dir(&folder.0).map_err(cannot_write)?;
    // Made on this computer first: SQLite cannot lock its file on every network disk.
    let here = tempfile::tempdir().map_err(cannot_write)?;
    let db = here.path().join(DB);
    store
        .back_up(&db)
        .map_err(|e| CoreError::Io(format!("error.backup.write: {e}")))?;
    fs::copy(&db, folder.0.join(DB)).map_err(cannot_write)?;
    drop(here);
    if !step(0, 0) {
        return Err(CoreError::Cancelled);
    }
    if let Some(from) = audio {
        let to = folder.0.join(AUDIO);
        fs::create_dir(&to).map_err(cannot_write)?;
        let ids: Vec<String> = store.list_recordings()?.into_iter().map(|r| r.id).collect();
        let mut copying = Copying {
            done: 0,
            total: size_of(from, &ids).map_err(cannot_read)?,
            step,
            from,
            to: &to,
        };
        for id in &ids {
            let _files = hold();
            copying.recording(id)?;
        }
    }
    finish(&folder.0, place, name)
}

/// A backup that the user chose, and what it has that is not here.
pub struct Found {
    backup: Backup,
    audio: PathBuf,
    /// The recordings that would come back.
    pub missing: Vec<String>,
}

/// Looks into a folder from [`make`]. `scratch` is a place for a copy of its database.
pub fn open(folder: &Path, store: &SqliteStore, scratch: &Path) -> Result<Found> {
    let db = folder.join(DB);
    if !db.is_file() {
        return Err(CoreError::Db("error.backup.unreadable".into()));
    }
    let backup = SqliteStore::open_backup(&db, scratch)?;
    Ok(Found {
        missing: backup.missing_from(store)?,
        backup,
        audio: folder.join(AUDIO),
    })
}

/// Brings the recordings back that are not here, with their audio if the backup has it. All of them or none.
pub fn restore(found: &Found, store: &SqliteStore, rec_dir: &Path, step: Step) -> Result<()> {
    let incoming = Unfinished(rec_dir.join(INCOMING));
    let _ = fs::remove_dir_all(&incoming.0);
    fs::create_dir_all(&incoming.0).map_err(cannot_write)?;
    let mut copying = Copying {
        done: 0,
        total: size_of(&found.audio, &found.missing).map_err(cannot_read)?,
        step,
        from: &found.audio,
        to: &incoming.0,
    };
    for id in &found.missing {
        copying.recording(id)?;
    }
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
                app.store
                    .insert_recording_only(&Recording {
                        id: id.to_string(),
                        source_type: SourceType::Live,
                        title: None,
                        duration_ms: 0,
                        sample_rate: 16_000,
                        created_at: String::new(),
                    })
                    .unwrap();
                app.put(&format!("{id}.wav"), id);
                app.put(&format!("{id}-mic.flac"), "mic");
            }
            app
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
                &self.store,
                Some(&audio),
                &self.at("disk"),
                "mojiroku 2026-12-30",
                || (),
                step,
            )
        }
        fn count(&self) -> usize {
            self.store.list_recordings().unwrap().len()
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
        assert_eq!(names(&folder), ["mojiroku.db", "recordings"]);
        assert_eq!(names(&folder.join(AUDIO)).len(), 4);
        assert_eq!(*steps.last().unwrap(), (78, 78));

        let new = App::new(&[B]);
        new.put(&format!("{B}.wav"), "changed here");
        fs::write(folder.join(AUDIO).join("notes.txt"), "of somebody").unwrap();
        let found = open(&folder, &new.store, new.dir.path()).unwrap();
        assert_eq!(found.missing, [A]);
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
        for stop_at in 0..4 {
            let mut n = 0;
            let made = app.make(&mut |_, _| {
                n += 1;
                n <= stop_at
            });
            assert!(matches!(made, Err(CoreError::Cancelled)));
            assert!(names(&app.at("disk")).is_empty());
        }
        let gone = make(
            &app.store,
            None,
            &app.at("gone"),
            "x",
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
            &old.store,
            None,
            &old.at("disk"),
            "x",
            || (),
            &mut |_, _| true,
        )
        .unwrap();
        assert_eq!(names(&folder), ["mojiroku.db"]);
        let new = App::new(&[]);
        let found = open(&folder, &new.store, new.dir.path()).unwrap();
        restore(&found, &new.store, &new.at("audio"), &mut |_, _| true).unwrap();
        assert_eq!(new.count(), 1);
        assert!(names(&new.at("audio")).is_empty());
    }

    #[test]
    fn another_folder_is_refused() {
        let app = App::new(&[]);
        let e = open(&app.at("disk"), &app.store, app.dir.path())
            .err()
            .unwrap();
        assert!(e.to_string().ends_with("error.backup.unreadable"));
    }
}
