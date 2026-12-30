//! The data folder, and its move from the folder of the old bundle ID (ADR-0079).

use std::path::{Path, PathBuf};

use std::time::{Duration, Instant};

use mojiroku_core::app_data;
use mojiroku_core::lang::Lang;
use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::{
    kCFUserNotificationCautionAlertLevel, kCFUserNotificationDefaultResponse, CFString,
    CFUserNotification,
};
use objc2_foundation::NSString;

/// An update starts the new version just before the old one ends.
const OTHER_APP_ENDS: Duration = Duration::from_secs(5);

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
    wait_for_other_app(&app_data::application_support(&home));
    Some(prepare_in(&home))
}

/// Ends this app unless the user quits the mojiroku that already runs. For macOS the version with the
/// old bundle ID is a different app that may run side by side, and an update in an old copy starts the
/// new version directly. They share the data: this one would delete the recording that the other one is
/// making.
fn wait_for_other_app(support: &Path) {
    while !other_app_ends() {
        let settings = crate::settings::load(&app_data::data_dir(support));
        if !ask_to_quit_other_app(Lang::from_code(settings.effective_language())) {
            std::process::exit(0);
        }
    }
}

fn other_app_ends() -> bool {
    let start = Instant::now();
    // Looks at the list anew each time: another copy may start while this one waits.
    while other_app_runs() {
        if start.elapsed() > OTHER_APP_ENDS {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

fn other_app_runs() -> bool {
    let own = std::process::id() as i32;
    [app_data::OLD_BUNDLE_ID, app_data::BUNDLE_ID]
        .iter()
        .flat_map(|id| {
            let id = NSString::from_str(id);
            NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).to_vec()
        })
        .map(|app| app.processIdentifier())
        .filter(|pid| *pid > 0 && *pid != own)
        // AppKit only notices the end of an app in a run loop, and there is none yet.
        // SAFETY: signal 0 is not sent, it only asks whether the process exists.
        .any(|pid| unsafe { libc::kill(pid, 0) } == 0)
}

/// `false` if the user gives up. Tauri's dialogs need the app, which must not start yet.
fn ask_to_quit_other_app(lang: Lang) -> bool {
    // Up to 0.14.0 the menu is in Japanese in both languages (Issue #598).
    let (title, text, go_on, give_up) = match lang {
        Lang::Ja => (
            "mojiroku はすでに動いています",
            "録音中の場合は、先に録音を停止してください。メニューバーの mojiroku のアイコンから「終了」を選んだあと、「続ける」を押してください。",
            "続ける",
            "やめる",
        ),
        Lang::En => (
            "mojiroku is already running",
            "If it is recording, stop the recording first. Click the mojiroku icon in the menu bar and choose “Quit” (“終了” in older versions), then click Continue.",
            "Continue",
            "Cancel",
        ),
    };
    let mut response = 0;
    // SAFETY: `response` outlives the call, and the pictures and sounds may be missing.
    let error = unsafe {
        CFUserNotification::display_alert(
            0.0,
            kCFUserNotificationCautionAlertLevel,
            None,
            None,
            None,
            Some(&CFString::from_str(title)),
            Some(&CFString::from_str(text)),
            Some(&CFString::from_str(go_on)),
            Some(&CFString::from_str(give_up)),
            None,
            &mut response,
        )
    };
    // The lowest two bits say which button it was.
    error == 0 && response & 0b11 == kCFUserNotificationDefaultResponse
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
