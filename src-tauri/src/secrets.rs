//! Store BYOK API keys and OAuth credentials.
//!
//! Keep secrets out of settings files.
//!
//! Debug builds use plaintext dev-secrets.json in app data. Rebuilds can change signing identity,
//! causing repeated Keychain prompts (ADR-0012). Use disposable credentials in development. Set
//! MOJIROKU_USE_KEYCHAIN=1 to test the release Keychain path.
//!
//! Never expose secret reads as JS commands.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Match the Keychain service name to the bundle identifier.
const SERVICE: &str = "com.daichi0812.mojiroku";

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

fn entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, name).map_err(|e| format!("keychain entry: {e}"))
}

// Plaintext development storage

/// Path to the development store in app data.
fn dev_store_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME 環境変数が無い")?;
    Ok(PathBuf::from(home)
        .join("Library/Application Support")
        .join(SERVICE)
        .join("dev-secrets.json"))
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
    entry(name)?
        .set_password(value)
        .map_err(|e| format!("keychain set: {e}"))
}

/// Return None for an absent secret.
pub fn get(name: &str) -> Result<Option<String>, String> {
    if use_file_store() {
        let _g = dev_lock();
        return Ok(dev_load()?.get(name).cloned());
    }
    match entry(name)?.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("keychain get: {e}")),
    }
}

/// Delete a secret. Missing entries count as success.
pub fn delete(name: &str) -> Result<(), String> {
    if use_file_store() {
        let _g = dev_lock();
        let mut m = dev_load()?;
        m.remove(name);
        return dev_save(&m);
    }
    match entry(name)?.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("keychain delete: {e}")),
    }
}

/// Report presence only for UI badges in both builds.
pub fn has(name: &str) -> Result<bool, String> {
    Ok(get(name)?.is_some())
}
