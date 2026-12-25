//! The data folder, and its move from the folder of the old bundle ID (ADR-0078).

use std::path::{Path, PathBuf};

use mojiroku_core::app_data;

/// Where the data is during this run.
pub(crate) struct DataFolder {
    pub(crate) path: PathBuf,
    /// It comes from the old bundle ID, and the user has not heard yet that macOS sees a new app
    /// without permissions.
    pub(crate) move_open: bool,
}

/// Moves the data of the old bundle ID. `None` for a build with another identifier: a trial app must
/// not take the data of the installed one.
pub(crate) fn prepare(identifier: &str) -> Option<DataFolder> {
    if identifier != app_data::BUNDLE_ID {
        return None;
    }
    // Tauri fails later with a reason if HOME is missing.
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(prepare_in(&home))
}

fn prepare_in(home: &Path) -> DataFolder {
    let support = app_data::application_support(home);
    if let Err(e) = app_data::move_old_data(&support) {
        // The old folder stays in use, and the next start tries again.
        eprintln!("[data-folder] the data keeps its old folder: {e}");
    }
    let path = app_data::data_dir(&support);
    let move_open = app_data::is_move_open(&path);
    if move_open {
        // Display preferences (frontend/src/lib/prefs.ts) are in the localStorage of WebKit.
        if let Err(e) = app_data::move_old_folder(&home.join("Library/WebKit")) {
            eprintln!("[data-folder] display preferences start anew: {e}");
        }
    }
    DataFolder { path, move_open }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trial_app_leaves_the_data_alone() {
        assert!(prepare("com.daichihotta.mojiroku.trial").is_none());
    }

    #[test]
    fn moves_the_data_and_the_display_preferences_once() {
        let home = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let old = |parent: &str| {
            home.join("Library")
                .join(parent)
                .join(app_data::OLD_BUNDLE_ID)
        };
        let new = |parent: &str| home.join("Library").join(parent).join(app_data::BUNDLE_ID);
        for (parent, file) in [
            ("Application Support", app_data::DB_FILE),
            ("WebKit", "salt"),
        ] {
            std::fs::create_dir_all(old(parent)).unwrap();
            std::fs::write(old(parent).join(file), "x").unwrap();
        }

        let data = prepare_in(&home);
        assert!(data.move_open);
        assert_eq!(data.path, new("Application Support"));
        assert!(data.path.join(app_data::DB_FILE).exists());
        assert!(new("WebKit").join("salt").exists());
        assert!(!old("WebKit").exists());

        app_data::finish_move(&data.path).unwrap();
        let next_start = prepare_in(&home);
        assert!(!next_start.move_open);
        assert_eq!(next_start.path, data.path);
        std::fs::remove_dir_all(home).unwrap();
    }
}
