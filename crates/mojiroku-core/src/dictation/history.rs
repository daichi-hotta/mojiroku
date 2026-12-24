//! What was dictated, kept on this Mac.
//!
//! It has a database of its own, `dictations.db`, so that the MCP server, "Ask" and the search over
//! recordings cannot reach it: they open `mojiroku.db` and nothing else. The audio lies beside it as
//! one WAV file for each dictation and goes after [`AUDIO_AGE`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::lang::Lang;

const AUDIO_FOLDER: &str = "dictations";
const AUDIO_AGE: Duration = Duration::from_secs(3 * 24 * 60 * 60);
const AUDIO_RATE: u32 = 16_000;

const DDL: &str = "
CREATE TABLE IF NOT EXISTS dictations (
  id         TEXT    PRIMARY KEY,
  created_at TEXT    NOT NULL,
  app        TEXT,
  lang       TEXT    NOT NULL,
  text       TEXT    NOT NULL,
  is_typed   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS dictations_by_time ON dictations (created_at);
";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Dictation {
    pub id: String,
    /// RFC 3339 in UTC.
    pub created_at: String,
    /// The name of the app that was in front.
    pub app: Option<String>,
    pub text: String,
    /// Whether the text went into the app. If not, it was only on the clipboard.
    pub is_typed: bool,
    /// Whether the audio is still there.
    pub has_audio: bool,
}

pub struct DictationHistory {
    connection: Mutex<Connection>,
    audio: PathBuf,
    /// Held while an entry and its file come or go, so that no file stays without its entry. Always
    /// taken before `connection`.
    pairs: Mutex<()>,
}

impl DictationHistory {
    /// Opens the history in the folder of the app's data.
    pub fn open(data_dir: &Path) -> Result<Self> {
        let audio = data_dir.join(AUDIO_FOLDER);
        fs::create_dir_all(&audio).map_err(io_error)?;
        let connection = Connection::open(data_dir.join("dictations.db"))?;
        // A deleted text must not stay in the free pages of the file.
        connection.pragma_update(None, "secure_delete", "ON")?;
        connection.execute_batch(DDL)?;
        Ok(Self {
            connection: Mutex::new(connection),
            audio,
            pairs: Mutex::new(()),
        })
    }

    /// `lang` is the language that Whisper listened for, and `samples` is mono at 16 kHz. The text is
    /// kept even if the audio cannot be written.
    pub fn add(
        &self,
        now: DateTime<Utc>,
        app: Option<&str>,
        lang: Lang,
        text: &str,
        is_typed: bool,
        samples: &[f32],
    ) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let _pair = self.pairs();
        self.connection().execute(
            "INSERT INTO dictations (id, created_at, app, lang, text, is_typed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, timestamp(now), app, lang.code(), text, is_typed],
        )?;
        write_audio(&self.audio_path(&id), samples)?;
        Ok(id)
    }

    /// The newest ones first, those before `before` if it is given. `search` finds a part of the text
    /// or of the name of the app.
    pub fn list(&self, search: &str, before: Option<&str>, limit: u32) -> Result<Vec<Dictation>> {
        let connection = self.connection();
        let mut statement = connection.prepare(
            "SELECT id, created_at, app, text, is_typed FROM dictations
             WHERE (?1 = '' OR instr(lower(text), lower(?1)) > 0
                    OR instr(lower(coalesce(app, '')), lower(?1)) > 0)
               AND (?2 IS NULL OR (created_at, id) <
                    (SELECT created_at, id FROM dictations WHERE id = ?2))
             ORDER BY created_at DESC, id DESC LIMIT ?3",
        )?;
        let rows =
            statement.query_map(params![search.trim(), before, limit], |row| self.read(row))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get(&self, id: &str) -> Result<Option<Dictation>> {
        let found = self
            .connection()
            .query_row(
                "SELECT id, created_at, app, text, is_typed FROM dictations WHERE id = ?1",
                [id],
                |row| self.read(row),
            )
            .optional()?;
        Ok(found)
    }

    /// The language that Whisper listened for.
    pub fn lang(&self, id: &str) -> Result<Option<Lang>> {
        let code: Option<String> = self
            .connection()
            .query_row("SELECT lang FROM dictations WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(code.map(|code| Lang::from_code(&code)))
    }

    pub fn count(&self) -> Result<u32> {
        let count = self
            .connection()
            .query_row("SELECT count(*) FROM dictations", [], |row| row.get(0))?;
        Ok(count)
    }

    /// For a correction by hand, or a second transcript that the user prefers.
    pub fn set_text(&self, id: &str, text: &str) -> Result<()> {
        let changed = self.connection().execute(
            "UPDATE dictations SET text = ?2 WHERE id = ?1",
            params![id, text],
        )?;
        match changed {
            0 => Err(CoreError::Db("error.dictation.gone".into())),
            _ => Ok(()),
        }
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let _pair = self.pairs();
        // First the audio: if that fails, the entry is still there to try again.
        if self.get(id)?.is_some() {
            remove(&self.audio_path(id))?;
        }
        self.connection()
            .execute("DELETE FROM dictations WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn delete_all(&self) -> Result<()> {
        let _pair = self.pairs();
        remove_audio(&self.audio, |_| Ok(true))?;
        self.connection().execute("DELETE FROM dictations", [])?;
        Ok(())
    }

    /// The WAV file of a dictation, while there is one.
    pub fn audio(&self, id: &str) -> Result<Option<PathBuf>> {
        Ok(self
            .get(id)?
            .filter(|dictation| dictation.has_audio)
            .map(|dictation| self.audio_path(&dictation.id)))
    }

    fn read(&self, row: &Row) -> rusqlite::Result<Dictation> {
        let id: String = row.get(0)?;
        Ok(Dictation {
            has_audio: self.audio_path(&id).exists(),
            id,
            created_at: row.get(1)?,
            app: row.get(2)?,
            text: row.get(3)?,
            is_typed: row.get(4)?,
        })
    }

    fn audio_path(&self, id: &str) -> PathBuf {
        self.audio.join(id).with_extension("wav")
    }

    fn pairs(&self) -> MutexGuard<'_, ()> {
        self.pairs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Removes the audio that is too old. Goes by the time of the files, so it needs no database and works
/// if that cannot be opened.
pub fn remove_old_audio(data_dir: &Path, now: SystemTime) -> Result<()> {
    remove_audio(&data_dir.join(AUDIO_FOLDER), |file| {
        let written = file.metadata()?.modified()?;
        Ok(now
            .duration_since(written)
            .is_ok_and(|age| age >= AUDIO_AGE))
    })
}

fn remove_audio(folder: &Path, is_old: impl Fn(&Path) -> io::Result<bool>) -> Result<()> {
    for file in fs::read_dir(folder).map_err(io_error)? {
        let path = file.map_err(io_error)?.path();
        if is_old(&path).map_err(io_error)? {
            remove(&path)?;
        }
    }
    Ok(())
}

/// Always as long, so that the order of the texts is the order in time.
fn timestamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn write_audio(path: &Path, samples: &[f32]) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: AUDIO_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let write = || {
        let mut file = hound::WavWriter::create(path, spec)?;
        for sample in samples {
            file.write_sample((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)?;
        }
        file.finalize()
    };
    write().map_err(|error: hound::Error| {
        // Half a file would play as if it were all.
        let _ = fs::remove_file(path);
        CoreError::Io(error.to_string())
    })
}

fn remove(file: &Path) -> Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_error(error)),
        _ => Ok(()),
    }
}

fn io_error(error: io::Error) -> CoreError {
    CoreError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    fn texts(found: Vec<Dictation>) -> Vec<String> {
        found.into_iter().map(|dictation| dictation.text).collect()
    }

    #[test]
    fn the_newest_text_comes_first_and_can_be_searched() {
        let folder = Folder::new();
        let history = DictationHistory::open(&folder.0).unwrap();
        for (minute, app, text) in [
            (1, Some("Slack"), "お疲れさまです"),
            (2, None, "Buy milk"),
            (3, Some("Mail"), "100% sure"),
        ] {
            let now = at("2026-12-24T10:00:00Z") + Duration::from_secs(minute * 60);
            history
                .add(now, app, Lang::Ja, text, app.is_some(), &[0.5])
                .unwrap();
        }
        let list = |search| texts(history.list(search, None, 10).unwrap());
        assert_eq!(list(""), ["100% sure", "Buy milk", "お疲れさまです"]);
        assert_eq!(list(" MILK "), ["Buy milk"]);
        assert_eq!(list("疲れ"), ["お疲れさまです"]);
        assert_eq!(list("slack"), ["お疲れさまです"]);
        assert_eq!(list("%"), ["100% sure"]);

        let first = history.list("", None, 1).unwrap().remove(0);
        assert_eq!(first.created_at, "2026-12-24T10:03:00.000Z");
        assert!(first.is_typed && first.has_audio);
        let next = history.list("", Some(&first.id), 1).unwrap().remove(0);
        assert_eq!((next.text.as_str(), next.is_typed), ("Buy milk", false));
    }

    #[test]
    fn dictations_of_the_same_moment_are_listed_once_each() {
        let folder = Folder::new();
        let history = DictationHistory::open(&folder.0).unwrap();
        for text in ["a", "b", "c"] {
            let now = at("2026-12-24T10:00:00Z");
            history.add(now, None, Lang::En, text, true, &[]).unwrap();
        }
        let mut found = Vec::new();
        let mut before = None;
        while let Some(next) = history.list("", before.as_deref(), 1).unwrap().pop() {
            before = Some(next.id);
            found.push(next.text);
        }
        found.sort();
        assert_eq!(found, ["a", "b", "c"]);
    }

    #[test]
    fn the_audio_goes_after_three_days_and_the_text_stays() {
        let folder = Folder::new();
        let history = DictationHistory::open(&folder.0).unwrap();
        let samples: Vec<f32> = (0..160).map(|n| (n as f32 / 9.0).sin()).collect();
        let now = at("2026-12-24T10:00:00Z");
        let old = history
            .add(now, None, Lang::En, "old", true, &samples)
            .unwrap();
        let later = now + Duration::from_secs(1);
        let new = history
            .add(later, None, Lang::En, "new", true, &samples)
            .unwrap();
        let written = SystemTime::now();
        fs::File::options()
            .write(true)
            .open(history.audio(&old).unwrap().unwrap())
            .and_then(|file| file.set_modified(written - AUDIO_AGE))
            .unwrap();

        remove_old_audio(&folder.0, written).unwrap();
        assert_eq!(history.audio(&old).unwrap(), None);
        assert_eq!(texts(history.list("", None, 9).unwrap()), ["new", "old"]);

        let mut audio = hound::WavReader::open(history.audio(&new).unwrap().unwrap()).unwrap();
        assert_eq!(audio.spec().sample_rate, AUDIO_RATE);
        let read: Vec<f32> = audio
            .samples::<i16>()
            .map(|sample| f32::from(sample.unwrap()) / f32::from(i16::MAX))
            .collect();
        assert_eq!(read.len(), samples.len());
        let farthest = read.iter().zip(&samples).map(|(a, b)| (a - b).abs());
        assert!(farthest.fold(0.0, f32::max) < 0.001);
    }

    #[test]
    fn a_text_can_be_corrected() {
        let folder = Folder::new();
        let history = DictationHistory::open(&folder.0).unwrap();
        let now = at("2026-12-24T10:00:00Z");
        let id = history
            .add(now, None, Lang::En, "recieve", true, &[])
            .unwrap();
        assert_eq!(history.lang(&id).unwrap(), Some(Lang::En));
        history.set_text(&id, "receive").unwrap();
        assert_eq!(history.get(&id).unwrap().unwrap().text, "receive");
        history.delete(&id).unwrap();
        assert!(history.set_text(&id, "gone").is_err());
        assert_eq!(history.lang(&id).unwrap(), None);
    }

    #[test]
    fn what_is_deleted_leaves_nothing_behind() {
        let folder = Folder::new();
        let history = DictationHistory::open(&folder.0).unwrap();
        let now = at("2026-12-24T10:00:00Z");
        let id = history
            .add(now, None, Lang::En, "first secret", true, &[0.1])
            .unwrap();
        history
            .add(now, None, Lang::En, "second secret", true, &[0.1])
            .unwrap();
        assert_eq!(history.count().unwrap(), 2);

        history.delete(&id).unwrap();
        assert_eq!(history.audio(&id).unwrap(), None);
        assert_eq!(texts(history.list("", None, 9).unwrap()), ["second secret"]);
        // Again, or something that never was: nothing happens.
        history.delete(&id).unwrap();
        history.delete("../dictations").unwrap();

        history.delete_all().unwrap();
        assert_eq!(history.count().unwrap(), 0);
        assert_eq!(fs::read_dir(&history.audio).unwrap().count(), 0);
        drop(history);
        let file = fs::read(folder.0.join("dictations.db")).unwrap();
        assert!(!file.windows(6).any(|part| part == b"secret"));
    }
    #[test]
    fn deleting_while_a_dictation_is_saved_leaves_no_audio_without_its_entry() {
        let folder = Folder::new();
        let history = DictationHistory::open(&folder.0).unwrap();
        let now = at("2026-12-24T10:00:00Z");
        let samples = vec![0.1; 16_000];
        std::thread::scope(|scope| {
            let saving = scope.spawn(|| {
                for _ in 0..40 {
                    history
                        .add(now, None, Lang::Ja, "text", true, &samples)
                        .unwrap();
                }
            });
            while !saving.is_finished() {
                history.delete_all().unwrap();
            }
        });
        let files = fs::read_dir(&history.audio).unwrap().count();
        assert_eq!(files as u32, history.count().unwrap());
    }
}
