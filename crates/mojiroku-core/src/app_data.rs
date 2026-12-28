//! Where the app keeps its data, and the move from the folder of the old bundle ID (ADR-0079).
//!
//! macOS names the folder in Application Support after the bundle ID. The app moves the old folder
//! before it opens anything. mojiroku-mcp only looks, because an update restarts it before the app.

use std::io;
use std::path::{Path, PathBuf};

/// Keep in sync with `identifier` in tauri.conf.json.
pub const BUNDLE_ID: &str = "com.daichihotta.mojiroku";
/// The bundle ID up to v0.13.0.
pub const OLD_BUNDLE_ID: &str = "com.daichi0812.mojiroku";

pub const DB_FILE: &str = "mojiroku.db";

/// The folder in which the apps of this user keep their data. `None` if the system does not name it.
///
/// On Windows the local one: the roaming one is copied between the computers of a company network, and
/// the models have several GB. The app from the Microsoft Store has another one (`store_base_dir`).
pub fn base_dir() -> Option<PathBuf> {
    let from = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    #[cfg(windows)]
    if crate::msix::is_packaged() {
        return Some(store_base_dir(
            &from("LOCALAPPDATA")?,
            &from("USERPROFILE")?,
        ));
    }
    if cfg!(windows) {
        from("LOCALAPPDATA")
    } else {
        from("HOME").map(|home| application_support(&home))
    }
}

/// The parent of the data folder for the app from the Microsoft Store (ADR-0087).
///
/// Windows deletes what a Store app writes to its app data together with the app, so the meetings lie
/// in the home folder. Not in the documents, which OneDrive may copy to the cloud. Someone who had the
/// installer before keeps the folder that has the history: Windows leaves that one alone.
#[cfg(any(windows, test))]
fn store_base_dir(local_app_data: &Path, home: &Path) -> PathBuf {
    let own = home.join("mojiroku");
    if !has_history(&own.join(BUNDLE_ID)) && has_history(&local_app_data.join(BUNDLE_ID)) {
        local_app_data.to_path_buf()
    } else {
        own
    }
}

/// Application Support of the user.
pub fn application_support(home: &Path) -> PathBuf {
    home.join("Library/Application Support")
}

/// The folder that holds the meetings now. The old one only while it has a history and the new one
/// has none: before the move, or if the move failed. Also while nobody can look into the old one, for
/// example on a disk that is not there: an empty history in the new folder would end the move for good.
pub fn data_dir(application_support: &Path) -> PathBuf {
    let new = application_support.join(BUNDLE_ID);
    let old = application_support.join(OLD_BUNDLE_ID);
    let closed =
        needs_move(application_support).unwrap_or(true) && std::fs::read_dir(&old).is_err();
    if !has_history(&new) && (has_history(&old) || closed) {
        old
    } else {
        new
    }
}

/// Lies in the data folder from before the move until `finish_move`, so that a start that was
/// interrupted is made up for by the next one.
const MOVE_MARK: &str = ".new-bundle-id";

/// In the mark of a move that failed, once the user was told: the next starts try to move the data
/// again, but do not tell the user again.
const TOLD: &str = "told";

fn was_told(data_dir: &Path) -> bool {
    std::fs::read_to_string(data_dir.join(MOVE_MARK)).is_ok_and(|mark| mark == TOLD)
}

/// Gives the old data folder its new name.
///
/// The old name stays as a link, for MCP clients that were given the path of the database, for a
/// server that still runs, and for going back to an older version.
pub fn move_old_data(application_support: &Path) -> io::Result<()> {
    let new = application_support.join(BUNDLE_ID);
    let old = application_support.join(OLD_BUNDLE_ID);
    // With two histories the new one counts, and the old one stays where it is.
    if !has_history(&new) && needs_move(application_support)? {
        // Without the mark nothing would lead to the steps after the rename, so nothing moves.
        if !was_told(&old) {
            std::fs::write(old.join(MOVE_MARK), "")?;
        }
        if has_history(&old) {
            set_aside(&new)?;
        }
        move_old_folder(application_support)?;
    }
    #[cfg(unix)]
    if new.join(MOVE_MARK).exists() && old.symlink_metadata().is_err() {
        // Everything is in place without the link, so an error is no reason to stop. `finish_move`
        // then keeps the mark, and the next start tries again.
        if let Err(e) = std::os::unix::fs::symlink(BUNDLE_ID, &old) {
            eprintln!("[app-data] no link at the old data folder: {e}");
        }
    }
    if was_told(&new) {
        // Nothing is left to do. Without the link the mark stays for the next start.
        if let Err(e) = finish_move(&new) {
            eprintln!("[app-data] the mark of the move stays: {e}");
        }
    }
    Ok(())
}

/// The data comes from the old bundle ID, and the app has not told the user yet what macOS wants
/// from them again. Also true if the data could not move.
pub fn is_move_open(data_dir: &Path) -> bool {
    data_dir.join(MOVE_MARK).exists() && !was_told(data_dir)
}

/// The user was told. Fails without a link at the old name. If the data could not move, the mark stays
/// for the next try.
pub fn finish_move(data_dir: &Path) -> io::Result<()> {
    if data_dir
        .file_name()
        .is_some_and(|name| name == OLD_BUNDLE_ID)
    {
        return std::fs::write(data_dir.join(MOVE_MARK), TOLD);
    }
    #[cfg(unix)]
    data_dir.with_file_name(OLD_BUNDLE_ID).symlink_metadata()?;
    std::fs::remove_file(data_dir.join(MOVE_MARK))
}

/// Renames `<parent>/<old bundle ID>` to `<parent>/<new bundle ID>` if there is one. Fails without
/// a change if the new folder has files.
pub fn move_old_folder(parent: &Path) -> io::Result<()> {
    if !needs_move(parent)? {
        return Ok(());
    }
    let new = parent.join(BUNDLE_ID);
    // Only removes an empty folder.
    match std::fs::remove_dir(&new) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    std::fs::rename(parent.join(OLD_BUNDLE_ID), new)
}

fn needs_move(parent: &Path) -> io::Result<bool> {
    let old = parent.join(OLD_BUNDLE_ID);
    match old.symlink_metadata() {
        // The link of an earlier move. Any other link is the user's own and moves like a folder.
        Ok(meta) => Ok(!(meta.is_symlink() && points_to(&old, &parent.join(BUNDLE_ID)))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Makes room for a history. Files without one can be there from a command line tool, for example
/// models.
fn set_aside(folder: &Path) -> io::Result<()> {
    match std::fs::remove_dir(folder) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {}
    }
    let mut aside = folder.with_file_name(format!("{BUNDLE_ID}.unused"));
    let mut n = 1;
    while aside.symlink_metadata().is_ok() {
        n += 1;
        aside.set_file_name(format!("{BUNDLE_ID}.unused-{n}"));
    }
    std::fs::rename(folder, aside)
}

fn points_to(link: &Path, target: &Path) -> bool {
    std::fs::read_link(link).is_ok_and(|to| {
        link.parent()
            .is_some_and(|parent| parent.join(to) == target)
    })
}

/// SQLite can leave an empty file where a reader looked for a database.
fn has_history(folder: &Path) -> bool {
    std::fs::metadata(folder.join(DB_FILE)).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Application Support with `files` as (path, content).
    fn support(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, content) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        dir
    }

    fn read(dir: &tempfile::TempDir, path: &str) -> String {
        fs::read_to_string(dir.path().join(path)).unwrap()
    }

    #[test]
    fn the_store_app_keeps_meetings_where_windows_does_not_delete_them() {
        let own = format!("home/mojiroku/{BUNDLE_ID}/{DB_FILE}");
        let installer = format!("local/{BUNDLE_ID}/{DB_FILE}");
        let models = format!("local/{BUNDLE_ID}/models/a.gguf");
        let base = |files: &[(&str, &str)]| {
            let dir = support(files);
            store_base_dir(&dir.path().join("local"), &dir.path().join("home"))
                .strip_prefix(dir.path())
                .unwrap()
                .to_path_buf()
        };
        assert_eq!(base(&[]), Path::new("home/mojiroku"));
        assert_eq!(base(&[(&models, "x")]), Path::new("home/mojiroku"));
        assert_eq!(base(&[(&installer, "x")]), Path::new("local"));
        // The installer came after the Store app: the meetings must not disappear.
        assert_eq!(
            base(&[(&installer, "x"), (&own, "x")]),
            Path::new("home/mojiroku")
        );
    }

    #[test]
    fn bundle_id_matches_the_app() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../src-tauri/tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], BUNDLE_ID);
    }

    // Nothing moves on Windows: no version there had the old bundle ID.
    #[cfg(unix)]
    #[test]
    fn moves_everything_and_leaves_a_link() {
        let dir = support(&[
            ("com.daichi0812.mojiroku/mojiroku.db", "history"),
            ("com.daichi0812.mojiroku/recordings/a.wav", "sound"),
        ]);
        assert_eq!(data_dir(dir.path()), dir.path().join(OLD_BUNDLE_ID));

        move_old_data(dir.path()).unwrap();

        assert_eq!(data_dir(dir.path()), dir.path().join(BUNDLE_ID));
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku/mojiroku.db"),
            "history"
        );
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku/recordings/a.wav"),
            "sound"
        );
        assert_eq!(read(&dir, "com.daichi0812.mojiroku/mojiroku.db"), "history");

        // The next start, before and after the user was told.
        assert!(is_move_open(&data_dir(dir.path())));
        move_old_data(dir.path()).unwrap();
        finish_move(&data_dir(dir.path())).unwrap();
        move_old_data(dir.path()).unwrap();
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku/mojiroku.db"),
            "history"
        );
    }

    #[test]
    fn a_new_user_gets_the_new_folder() {
        let dir = support(&[]);
        move_old_data(dir.path()).unwrap();
        assert_eq!(data_dir(dir.path()), dir.path().join(BUNDLE_ID));
        assert!(!dir.path().join(OLD_BUNDLE_ID).exists());
    }

    #[test]
    fn an_empty_new_folder_is_no_obstacle() {
        let dir = support(&[("com.daichi0812.mojiroku/mojiroku.db", "history")]);
        fs::create_dir(dir.path().join(BUNDLE_ID)).unwrap();
        move_old_data(dir.path()).unwrap();
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku/mojiroku.db"),
            "history"
        );
    }

    #[test]
    fn a_history_in_the_new_folder_is_never_replaced() {
        let dir = support(&[
            ("com.daichi0812.mojiroku/mojiroku.db", "old"),
            ("com.daichihotta.mojiroku/mojiroku.db", "new"),
        ]);
        move_old_data(dir.path()).unwrap();
        assert_eq!(data_dir(dir.path()), dir.path().join(BUNDLE_ID));
        assert_eq!(read(&dir, "com.daichi0812.mojiroku/mojiroku.db"), "old");
        assert_eq!(read(&dir, "com.daichihotta.mojiroku/mojiroku.db"), "new");
    }

    #[test]
    fn files_without_a_history_make_room() {
        let dir = support(&[
            ("com.daichi0812.mojiroku/mojiroku.db", "history"),
            ("com.daichihotta.mojiroku/mojiroku.db", ""),
            ("com.daichihotta.mojiroku/models/m.bin", "model"),
            ("com.daichihotta.mojiroku.unused/a", "from before"),
        ]);
        assert_eq!(data_dir(dir.path()), dir.path().join(OLD_BUNDLE_ID));
        move_old_data(dir.path()).unwrap();
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku/mojiroku.db"),
            "history"
        );
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku.unused-2/models/m.bin"),
            "model"
        );
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku.unused/a"),
            "from before"
        );
    }

    /// The app died between the rename and the link.
    #[cfg(unix)]
    #[test]
    fn the_next_start_makes_up_for_a_missing_link() {
        let dir = support(&[("com.daichi0812.mojiroku/mojiroku.db", "history")]);
        move_old_data(dir.path()).unwrap();
        fs::remove_file(dir.path().join(OLD_BUNDLE_ID)).unwrap();
        assert!(finish_move(&data_dir(dir.path())).is_err());

        move_old_data(dir.path()).unwrap();
        assert_eq!(read(&dir, "com.daichi0812.mojiroku/mojiroku.db"), "history");

        // Later it is the user's to delete.
        finish_move(&data_dir(dir.path())).unwrap();
        fs::remove_file(dir.path().join(OLD_BUNDLE_ID)).unwrap();
        move_old_data(dir.path()).unwrap();
        assert!(!dir.path().join(OLD_BUNDLE_ID).exists());
    }

    /// The app then goes on with the old folder instead of an empty history.
    #[test]
    fn a_failed_move_keeps_the_old_folder_in_use() {
        let dir = support(&[("com.daichi0812.mojiroku/mojiroku.db", "history")]);
        // A file is no folder that could be replaced or removed.
        fs::write(dir.path().join(BUNDLE_ID), "").unwrap();
        assert!(move_old_folder(dir.path()).is_err());
        assert_eq!(data_dir(dir.path()), dir.path().join(OLD_BUNDLE_ID));
        assert_eq!(read(&dir, "com.daichi0812.mojiroku/mojiroku.db"), "history");
    }

    #[cfg(unix)]
    #[test]
    fn a_move_that_keeps_failing_tells_the_user_once() {
        let dir = support(&[
            ("com.daichi0812.mojiroku/mojiroku.db", ""),
            ("com.daichihotta.mojiroku/a", ""),
        ]);
        let old = dir.path().join(OLD_BUNDLE_ID);
        // Without a history in the old folder, the file in the new one makes the move fail.
        assert!(move_old_data(dir.path()).is_err());
        assert!(is_move_open(&old));
        finish_move(&old).unwrap();
        assert!(move_old_data(dir.path()).is_err());
        assert!(!is_move_open(&old));

        // With one, the new folder makes room. The data moves, and the user hears nothing.
        fs::write(old.join(DB_FILE), "history").unwrap();
        assert_eq!(data_dir(dir.path()), old);
        move_old_data(dir.path()).unwrap();
        let new = data_dir(dir.path());
        assert_eq!(new, dir.path().join(BUNDLE_ID));
        assert!(!new.join(MOVE_MARK).exists());
        assert_eq!(read(&dir, "com.daichi0812.mojiroku/mojiroku.db"), "history");
    }

    #[test]
    fn nothing_moves_without_the_mark() {
        let dir = support(&[("com.daichi0812.mojiroku/mojiroku.db", "history")]);
        // A folder cannot be written like a file.
        fs::create_dir(dir.path().join(OLD_BUNDLE_ID).join(MOVE_MARK)).unwrap();
        assert!(move_old_data(dir.path()).is_err());
        assert_eq!(data_dir(dir.path()), dir.path().join(OLD_BUNDLE_ID));
        assert!(!dir.path().join(BUNDLE_ID).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_disk_is_no_reason_for_an_empty_history() {
        let dir = support(&[]);
        let old = dir.path().join(OLD_BUNDLE_ID);
        std::os::unix::fs::symlink(dir.path().join("disk"), &old).unwrap();
        assert!(move_old_data(dir.path()).is_err());
        assert_eq!(data_dir(dir.path()), old);

        // The disk is back.
        fs::create_dir(dir.path().join("disk")).unwrap();
        fs::write(dir.path().join("disk/mojiroku.db"), "history").unwrap();
        move_old_data(dir.path()).unwrap();
        assert_eq!(data_dir(dir.path()), dir.path().join(BUNDLE_ID));
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku/mojiroku.db"),
            "history"
        );
    }

    /// A file stands in for a folder without permission, which root can read all the same.
    #[test]
    fn an_old_folder_that_cannot_be_read_stays_in_use() {
        let dir = support(&[(OLD_BUNDLE_ID, "")]);
        assert!(move_old_data(dir.path()).is_err());
        assert_eq!(data_dir(dir.path()), dir.path().join(OLD_BUNDLE_ID));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_the_user_put_on_another_disk_stays_there() {
        let dir = support(&[("disk/mojiroku.db", "history")]);
        let disk = dir.path().join("disk");
        std::os::unix::fs::symlink(&disk, dir.path().join(OLD_BUNDLE_ID)).unwrap();
        move_old_data(dir.path()).unwrap();
        assert_eq!(fs::read_link(dir.path().join(BUNDLE_ID)).unwrap(), disk);
        assert_eq!(
            read(&dir, "com.daichihotta.mojiroku/mojiroku.db"),
            "history"
        );
        move_old_data(dir.path()).unwrap();
    }

    /// The MCP server can hold the database open while the app moves the folder.
    #[cfg(unix)]
    #[test]
    fn an_open_reader_sees_what_is_written_after_the_move() {
        use crate::store::SqliteStore;
        use crate::{Recording, SourceType};

        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join(OLD_BUNDLE_ID);
        fs::create_dir(&old).unwrap();
        drop(SqliteStore::open(&old.join(DB_FILE)).unwrap());
        let reader = SqliteStore::open_readonly(&data_dir(dir.path()).join(DB_FILE)).unwrap();
        assert!(reader.list_recordings().unwrap().is_empty());

        move_old_data(dir.path()).unwrap();
        let app = SqliteStore::open(&data_dir(dir.path()).join(DB_FILE)).unwrap();
        app.insert_recording_only(&Recording {
            id: "r1".into(),
            source_type: SourceType::File,
            title: None,
            duration_ms: 1_000,
            sample_rate: 16_000,
            created_at: "2026-12-25T00:00:00Z".into(),
        })
        .unwrap();

        assert_eq!(reader.list_recordings().unwrap().len(), 1);
        drop(reader);
        assert_eq!(app.list_recordings().unwrap().len(), 1);
    }
}
