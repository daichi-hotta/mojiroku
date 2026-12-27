//! Store BYOK API keys and OAuth credentials.
//!
//! Keep secrets out of settings files.
//!
//! Debug builds use plaintext dev-secrets.json in app data. Rebuilds can change signing identity,
//! causing repeated Keychain prompts (ADR-0012). Use disposable credentials in development. Set
//! MOJIROKU_USE_KEYCHAIN=1 to test the release Keychain path.
//!
//! Never expose secret reads as JS commands.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use keyring::{Entry, Error};
use mojiroku_core::app_data;
#[cfg(target_os = "macos")]
use security_framework::passwords::delete_generic_password;
#[cfg(target_os = "macos")]
use security_framework_sys::base::{errSecAuthFailed, errSecItemNotFound};

use crate::oauth::{GOOGLE_ACCESS_KEY, GOOGLE_EXPIRY_KEY};

/// The Keychain service name is the bundle identifier of the running app.
static SERVICE: OnceLock<String> = OnceLock::new();
/// Where versions up to v0.13.0 saved them.
const OLD_SERVICE: &str = app_data::OLD_BUNDLE_ID;

/// Called once at the start.
pub(crate) fn use_bundle_id(identifier: &str) {
    let _ = SERVICE.set(identifier.to_string());
}

fn service() -> &'static str {
    SERVICE
        .get()
        .map_or(app_data::BUNDLE_ID, |identifier| identifier)
}

/// A trial app must not take or delete the secrets of the installed one. Only macOS had versions with
/// the old bundle ID.
fn takes_over_old_secrets() -> bool {
    cfg!(target_os = "macos") && service() == app_data::BUNDLE_ID
}

/// Serialize development store access to avoid losing concurrent updates.
static DEV_LOCK: Mutex<()> = Mutex::new(());

/// BYOK account name per provider.
pub fn byok_key_name(provider: &str) -> String {
    format!("byok_api_key_{provider}")
}

/// Keychain account for the Notion integration token.
pub(crate) const NOTION_TOKEN_KEY: &str = "notion_token";

/// Keychain account for the Slack webhook URL.
pub(crate) const SLACK_WEBHOOK_KEY: &str = "slack_webhook_url";

/// Keychain account for the private iCal URL.
pub(crate) const CALENDAR_ICAL_KEY: &str = "calendar_ical_url";

/// Use plaintext only in debug builds without the Keychain override.
fn use_file_store() -> bool {
    cfg!(debug_assertions) && std::env::var_os("MOJIROKU_USE_KEYCHAIN").is_none()
}

// Keychain storage

fn entry(service: &str, name: &str) -> Result<Entry, String> {
    Entry::new(service, name).map_err(|e| format!("keychain entry: {e}"))
}

/// Saved in place of a secret that must not come back from the item of the old bundle ID: the user
/// told macOS not to give it out, or deleted it here and macOS kept the old item.
const NO_SECRET: &str = "no secret";

/// Secrets that the user saved or deleted in this run, or refused. Held for every change of a new
/// item, never while macOS asks the user.
static SETTLED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn settled() -> MutexGuard<'static, BTreeSet<String>> {
    SETTLED.lock().unwrap_or_else(|p| p.into_inner())
}

/// One question of macOS at a time, or it shows the same one twice.
static ASKING: Mutex<()> = Mutex::new(());

fn read_keychain(name: &str) -> Result<Option<String>, String> {
    let new = entry(service(), name)?;
    // The Google ones are short-lived. The refresh token gets new ones, so macOS need not ask the
    // user for them.
    if !takes_over_old_secrets() || [GOOGLE_ACCESS_KEY, GOOGLE_EXPIRY_KEY].contains(&name) {
        return Ok(password(&new)?.and_then(present));
    }
    read_or_copy(name, &new, &entry(OLD_SERVICE, name)?)
}

fn present(value: String) -> Option<String> {
    (value != NO_SECRET).then_some(value)
}

/// Read a secret. One that only the old bundle ID saved is saved for the new one too, so macOS asks
/// the user only once (ADR-0079). The old one stays for older versions.
fn read_or_copy(name: &str, new: &Entry, old: &Entry) -> Result<Option<String>, String> {
    if let Some(value) = password(new)? {
        return Ok(present(value));
    }
    let _one = ASKING.lock().unwrap_or_else(|p| p.into_inner());
    // Another thread may have copied it in the meantime.
    if let Some(value) = password(new)? {
        return Ok(present(value));
    }
    if settled().contains(name) {
        return Ok(None);
    }
    let value = match old.get_password() {
        Ok(value) => value,
        Err(Error::NoEntry) => return Ok(None),
        // The user can enter it again.
        Err(e) if is_refusal(&e) => NO_SECRET.to_string(),
        Err(e) => return Err(format!("keychain get: {e}")),
    };
    let mut settled = settled();
    if settled.contains(name) {
        // The user saved or deleted it while macOS was asking.
        return Ok(password(new)?.and_then(present));
    }
    if let Err(e) = new.set_password(&value) {
        eprintln!("[secrets] not copied, macOS will ask again: {e}");
    }
    if value == NO_SECRET {
        settled.insert(name.to_string());
    }
    Ok(present(value))
}

/// The user clicked Deny or Cancel. Anything else can pass, for example a locked Keychain.
#[cfg(target_os = "macos")]
fn is_refusal(error: &Error) -> bool {
    const USER_CANCELED: i32 = -128;
    let Error::PlatformFailure(error) = error else {
        return false;
    };
    error
        .downcast_ref::<security_framework::base::Error>()
        .is_some_and(|e| [USER_CANCELED, errSecAuthFailed].contains(&e.code()))
}

/// Windows gives an app its own secrets without a question.
#[cfg(not(target_os = "macos"))]
fn is_refusal(_error: &Error) -> bool {
    false
}

fn save(name: &str, new: &Entry, value: &str) -> Result<(), String> {
    let mut settled = settled();
    new.set_password(value)
        .map_err(|e| format!("keychain set: {e}"))?;
    settled.insert(name.to_string());
    Ok(())
}

fn delete_both(
    name: &str,
    new: &Entry,
    delete_old: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    save(name, new, NO_SECRET)?;
    delete_old()?;
    let _settled = settled();
    // Unless the user has saved a new one since.
    if password(new)?.as_deref() == Some(NO_SECRET) {
        remove(new)?;
    }
    Ok(())
}

/// By name and without reading it, which would make macOS ask the user.
#[cfg(target_os = "macos")]
fn delete_old_item(name: &str) -> Result<(), String> {
    if !takes_over_old_secrets() {
        return Ok(());
    }
    match delete_generic_password(OLD_SERVICE, name) {
        Ok(()) => Ok(()),
        Err(e) if e.code() == errSecItemNotFound => Ok(()),
        Err(e) => Err(format!("keychain delete: {e}")),
    }
}

#[cfg(not(target_os = "macos"))]
fn delete_old_item(_name: &str) -> Result<(), String> {
    Ok(())
}

fn password(entry: &Entry) -> Result<Option<String>, String> {
    match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("keychain get: {e}")),
    }
}

/// Missing entries count as success.
fn remove(entry: &Entry) -> Result<(), String> {
    match entry.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("keychain delete: {e}")),
    }
}

// Plaintext development storage

/// Path to the development store in app data.
fn dev_store_path() -> Result<PathBuf, String> {
    let support = app_data::base_dir().ok_or("データを保存するフォルダが分からない")?;
    let data_dir = if service() == app_data::BUNDLE_ID {
        app_data::data_dir(&support)
    } else {
        support.join(service())
    };
    Ok(data_dir.join("dev-secrets.json"))
}

fn dev_load() -> Result<BTreeMap<String, String>, String> {
    let p = dev_store_path()?;
    match std::fs::read(&p) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("dev-secrets parse: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("dev-secrets read: {e}")),
    }
}

fn dev_save(map: &BTreeMap<String, String>) -> Result<(), String> {
    let p = dev_store_path()?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("dev-secrets mkdir: {e}"))?;
    }
    let json = serde_json::to_vec_pretty(map).map_err(|e| format!("dev-secrets serialize: {e}"))?;
    // Write a temporary file with restricted permissions and rename atomically.
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| format!("dev-secrets write: {e}"))?;
    // On Windows only the user can read their own local app data.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &p).map_err(|e| format!("dev-secrets rename: {e}"))?;
    Ok(())
}

/// Recover a poisoned lock for development use.
fn dev_lock() -> std::sync::MutexGuard<'static, ()> {
    DEV_LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

// Public API

/// Store or replace a secret.
pub fn set(name: &str, value: &str) -> Result<(), String> {
    if use_file_store() {
        let _g = dev_lock();
        let mut m = dev_load()?;
        m.insert(name.to_string(), value.to_string());
        return dev_save(&m);
    }
    save(name, &entry(service(), name)?, value)
}

/// Return None for an absent secret.
pub fn get(name: &str) -> Result<Option<String>, String> {
    if use_file_store() {
        let _g = dev_lock();
        return Ok(dev_load()?.get(name).cloned());
    }
    read_keychain(name)
}

/// Delete a secret. Missing entries count as success.
pub fn delete(name: &str) -> Result<(), String> {
    if use_file_store() {
        let _g = dev_lock();
        let mut m = dev_load()?;
        m.remove(name);
        return dev_save(&m);
    }
    delete_both(name, &entry(service(), name)?, || delete_old_item(name))
}

/// Report presence only for UI badges in both builds.
pub fn has(name: &str) -> Result<bool, String> {
    Ok(get(name)?.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyring::mock::MockCredential;

    fn keychain_item(value: Option<&str>) -> Entry {
        let entry = Entry::new_with_credential(Box::new(MockCredential::default()));
        if let Some(value) = value {
            entry.set_password(value).unwrap();
        }
        entry
    }

    /// `SETTLED` is shared, so each test needs a name of its own.
    #[test]
    fn a_secret_of_the_old_bundle_id_is_copied() {
        let (new, old) = (keychain_item(None), keychain_item(Some("key")));
        assert_eq!(read_or_copy("copied", &new, &old), Ok(Some("key".into())));
        assert_eq!(password(&new), Ok(Some("key".into())));
        assert_eq!(password(&old), Ok(Some("key".into())));
    }

    #[test]
    fn a_newer_secret_wins_over_the_old_one() {
        let (new, old) = (keychain_item(None), keychain_item(Some("old")));
        save("newer", &new, "new").unwrap();
        assert_eq!(read_or_copy("newer", &new, &old), Ok(Some("new".into())));
    }

    #[test]
    fn no_secret_anywhere_is_no_error() {
        let (new, old) = (keychain_item(None), keychain_item(None));
        assert_eq!(read_or_copy("none", &new, &old), Ok(None));
        assert_eq!(delete_both("none", &new, || remove(&old)), Ok(()));
    }

    #[cfg(target_os = "macos")]
    fn fail_once(entry: &Entry, code: i32) {
        let mock: &MockCredential = entry.get_credential().downcast_ref().unwrap();
        let error = security_framework::base::Error::from_code(code);
        mock.set_error(Error::PlatformFailure(Box::new(error)));
    }

    #[cfg(target_os = "macos")]
    /// Also at the next start, when `SETTLED` is empty.
    #[test]
    fn macos_is_not_asked_again_after_a_refusal() {
        for code in [-128, errSecAuthFailed] {
            let (new, old) = (keychain_item(None), keychain_item(Some("key")));
            settled().remove("refused");
            fail_once(&old, code);
            assert_eq!(read_or_copy("refused", &new, &old), Ok(None));
            settled().remove("refused");
            // The mock would give it out now.
            assert_eq!(read_or_copy("refused", &new, &old), Ok(None));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn another_error_is_no_refusal() {
        const INTERACTION_NOT_ALLOWED: i32 = -25308;
        let (new, old) = (keychain_item(None), keychain_item(Some("key")));
        fail_once(&old, INTERACTION_NOT_ALLOWED);
        assert!(read_or_copy("locked", &new, &old).is_err());
        assert_eq!(read_or_copy("locked", &new, &old), Ok(Some("key".into())));
    }

    #[test]
    fn a_deleted_secret_stays_deleted() {
        let (new, old) = (keychain_item(Some("key")), keychain_item(Some("key")));
        assert_eq!(delete_both("deleted", &new, || remove(&old)), Ok(()));
        assert_eq!(password(&new), Ok(None));
        assert_eq!(password(&old), Ok(None));
    }

    /// Also at the next start, when `SETTLED` is empty.
    #[test]
    fn an_old_item_that_macos_keeps_does_not_come_back() {
        let (new, old) = (keychain_item(Some("key")), keychain_item(Some("key")));
        assert!(delete_both("kept", &new, || Err("no".into())).is_err());
        settled().remove("kept");
        assert_eq!(read_or_copy("kept", &new, &old), Ok(None));
        save("kept", &new, "again").unwrap();
        assert_eq!(read_or_copy("kept", &new, &old), Ok(Some("again".into())));
    }

    /// `delete_old` stands for the time in which macOS asks the user.
    #[test]
    fn a_secret_saved_during_a_delete_stays() {
        let new = keychain_item(Some("key"));
        let deleted = delete_both("during", &new, || save("during", &new, "next"));
        assert_eq!(deleted, Ok(()));
        assert_eq!(password(&new), Ok(Some("next".into())));
    }
}
