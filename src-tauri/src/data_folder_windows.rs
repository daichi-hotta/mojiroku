//! The data folder on Windows. No version there had the old bundle ID, so nothing moves (ADR-0079).

use std::path::PathBuf;

use mojiroku_core::app_data;

/// Where the data is during this run.
pub(crate) struct DataFolder {
    pub(crate) path: PathBuf,
}

/// Local app data, not the roaming folder that Tauri names: see `app_data::base_dir`. `None` if
/// Windows does not say where it is.
pub(crate) fn prepare(identifier: &str) -> Option<DataFolder> {
    let path = app_data::base_dir()?.join(identifier);
    Some(DataFolder { path })
}
