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
use std::sync::Mutex;

use keyring::{Entry, Error};
use mojiroku_core::app_data;

use crate::oauth::{GOOGLE_ACCESS_KEY, GOOGLE_EXPIRY_KEY};

/// Match the Keychain service name to the bundle identifier.
const SERVICE: &str = app_data::BUNDLE_ID;
/// Where versions up to v0.13.0 saved them.
const OLD_SERVICE: &str = app_data::OLD_BUNDLE_ID;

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

/// Secrets of the old bundle ID that macOS did not give out during this run.
static REFUSED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn read_keychain(name: &str) -> Result<Option<String>, String> {
    let new = entry(SERVICE, name)?;
    if let Some(value) = password(&new)? {
        return Ok(Some(value));
    }
    // Short-lived. The refresh token gets new ones, so macOS need not ask the user for them.
    if [GOOGLE_ACCESS_KEY, GOOGLE_EXPIRY_KEY].contains(&name) {
        return Ok(None);
    }
    // One thread at a time, or macOS shows the same question twice.
    let mut refused = REFUSED.lock().unwrap_or_else(|p| p.into_inner());
    if refused.contains(name) {
        return Ok(None);
    }
    let value = copy_from_old(&new, &entry(OLD_SERVICE, name)?);
    if value.is_err() {
        refused.insert(name.to_string());
    }
    value.or_else(|e| {
        // The user can enter it again.
        eprintln!("[secrets] {name} of the old bundle ID: {e}");
        Ok(None)
    })
}

/// Read a secret that the old bundle ID saved, and save it for the new one, so macOS asks the user
/// only once (ADR-0078). The old one stays for older versions.
fn copy_from_old(new: &Entry, old: &Entry) -> Result<Option<String>, String> {
    // Another thread may have copied it in the meantime.
    if let Some(value) = password(new)? {
        return Ok(Some(value));
    }
    let Some(value) = password(old)? else {
        return Ok(None);
    };
    if let Err(e) = new.set_password(&value) {
        eprintln!("[secrets] not copied, macOS will ask again: {e}");
    }
    Ok(Some(value))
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
    let home = std::env::var_os("HOME").ok_or("HOME 環境変数が無い")?;
    let support = app_data::application_support(&PathBuf::from(home));
    Ok(app_data::data_dir(&support).join("dev-secrets.json"))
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
    use std::os::unix::fs::PermissionsExt;
    let p = dev_store_path()?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("dev-secrets mkdir: {e}"))?;
    }
    let json = serde_json::to_vec_pretty(map).map_err(|e| format!("dev-secrets serialize: {e}"))?;
    // Write a temporary file with restricted permissions and rename atomically.
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| format!("dev-secrets write: {e}"))?;
    let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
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
    entry(SERVICE, name)?
        .set_password(value)
        .map_err(|e| format!("keychain set: {e}"))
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
    // The old one first: left alone, it would come back with the next read.
    remove(&entry(OLD_SERVICE, name)?)?;
    remove(&entry(SERVICE, name)?)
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

    #[test]
    fn a_secret_of_the_old_bundle_id_is_copied() {
        let (new, old) = (keychain_item(None), keychain_item(Some("key")));
        assert_eq!(copy_from_old(&new, &old), Ok(Some("key".into())));
        assert_eq!(password(&new), Ok(Some("key".into())));
        assert_eq!(password(&old), Ok(Some("key".into())));
    }

    #[test]
    fn a_newer_secret_wins_over_the_old_one() {
        let (new, old) = (keychain_item(Some("new")), keychain_item(Some("old")));
        assert_eq!(copy_from_old(&new, &old), Ok(Some("new".into())));
    }

    #[test]
    fn no_secret_anywhere_is_no_error() {
        let (new, old) = (keychain_item(None), keychain_item(None));
        assert_eq!(copy_from_old(&new, &old), Ok(None));
        assert_eq!(remove(&new), Ok(()));
    }
}
