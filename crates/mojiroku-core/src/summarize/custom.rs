//! User-written summary templates (Issue #295, first part of #189).
//!
//! They live in `summary_templates.json` in the app data directory, written like
//! `settings.json` (temp file, then rename). They are not in SQLite, so the schema version
//! stays the same and `mojiroku-mcp` keeps reading the database.
//! A file that cannot be read or parsed is `error.template.unreadable` and is never overwritten.

use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

pub const FILE: &str = "summary_templates.json";
/// Prefix of every custom id, so a custom id never equals a built-in one.
pub const ID_PREFIX: &str = "custom:";
pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_PROMPT_CHARS: usize = 4000;
pub const MAX_TEMPLATES: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTemplate {
    pub id: String,
    pub name: String,
    pub prompt: String,
}

/// Serializes every load-modify-save, so two saves at the same time neither lose a template
/// nor write the shared temp file together.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn write_lock() -> MutexGuard<'static, ()> {
    WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn key(k: &str) -> CoreError {
    CoreError::Db(k.into())
}

/// The saved templates. A missing file is an empty list.
pub fn load(data_dir: &Path) -> Result<Vec<CustomTemplate>> {
    let path = data_dir.join(FILE);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(key(&format!("error.template.unreadable: {e}"))),
    };
    serde_json::from_slice(&bytes).map_err(|e| key(&format!("error.template.unreadable: {e}")))
}

fn save(data_dir: &Path, templates: &[CustomTemplate]) -> Result<()> {
    let path = data_dir.join(FILE);
    let tmp = path.with_extension("json.tmp");
    // Synced before the rename, so a crash cannot leave an empty file that `load` refuses.
    let written = serde_json::to_vec_pretty(templates)
        .map_err(std::io::Error::from)
        .and_then(|json| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
            std::fs::rename(&tmp, &path)
        });
    written.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        key(&format!("error.template.save_failed: {e}"))
    })
}

/// Trim and check name and prompt. Transcript-marker lines are removed from the prompt first,
/// as `build_prompt` would, so a prompt of only markers is empty.
fn validate(name: &str, prompt: &str) -> Result<(String, String)> {
    let prompt = super::strip_transcript_markers(prompt);
    let (name, prompt) = (name.trim(), prompt.trim());
    if name.is_empty() || prompt.is_empty() {
        return Err(key("error.template.empty"));
    }
    if name.chars().count() > MAX_NAME_CHARS || prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(key("error.template.too_long"));
    }
    Ok((name.to_string(), prompt.to_string()))
}

pub fn add(data_dir: &Path, name: &str, prompt: &str) -> Result<CustomTemplate> {
    let (name, prompt) = validate(name, prompt)?;
    let _guard = write_lock();
    let mut all = load(data_dir)?;
    if all.len() >= MAX_TEMPLATES {
        return Err(key("error.template.too_many"));
    }
    let t = CustomTemplate {
        id: format!("{ID_PREFIX}{}", uuid::Uuid::new_v4()),
        name,
        prompt,
    };
    all.push(t.clone());
    save(data_dir, &all)?;
    Ok(t)
}

pub fn update(data_dir: &Path, id: &str, name: &str, prompt: &str) -> Result<CustomTemplate> {
    let (name, prompt) = validate(name, prompt)?;
    let _guard = write_lock();
    let mut all = load(data_dir)?;
    let t = all
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or_else(|| key("error.template.not_found"))?;
    t.name = name;
    t.prompt = prompt;
    let t = t.clone();
    save(data_dir, &all)?;
    Ok(t)
}

pub fn delete(data_dir: &Path, id: &str) -> Result<()> {
    let _guard = write_lock();
    let mut all = load(data_dir)?;
    let before = all.len();
    all.retain(|t| t.id != id);
    if all.len() == before {
        return Err(key("error.template.not_found"));
    }
    save(data_dir, &all)
}

/// Those of `from` that are not in `here`, as many as there is room for, and how many do not fit. One with the same
/// id is here already, whatever became of it. One with the same name and text under another id is not: minutes know
/// their template by its id.
pub fn missing(here: &[CustomTemplate], from: &[CustomTemplate]) -> (Vec<CustomTemplate>, usize) {
    let mut new: Vec<CustomTemplate> = Vec::new();
    for t in from {
        let ours = t.id.starts_with(ID_PREFIX)
            && validate(&t.name, &t.prompt).is_ok_and(|v| v == (t.name.clone(), t.prompt.clone()));
        if ours && !here.iter().chain(&new).any(|k| k.id == t.id) {
            new.push(t.clone());
        }
    }
    let all = new.len();
    new.truncate(MAX_TEMPLATES.saturating_sub(here.len()));
    let left = all - new.len();
    (new, left)
}

/// Adds the [`missing`] ones under their ids, so that minutes made with them know their name again. Returns how many
/// were added and how many did not fit.
pub fn add_missing(data_dir: &Path, from: &[CustomTemplate]) -> Result<(usize, usize)> {
    // Then it does not matter whether those that are here can be read.
    if from.is_empty() {
        return Ok((0, 0));
    }
    let _guard = write_lock();
    let mut all = load(data_dir)?;
    let (new, left) = missing(&all, from);
    let added = new.len();
    if added > 0 {
        all.extend(new);
        save(data_dir, &all)?;
    }
    Ok((added, left))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("mj-custom-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn add_update_delete_round_trip() {
        let d = tmp_dir("crud");
        assert!(load(&d).unwrap().is_empty());
        let t = add(&d, "  1on1  ", " 要点を3つ \n").unwrap();
        assert!(t.id.starts_with(ID_PREFIX));
        assert_eq!((t.name.as_str(), t.prompt.as_str()), ("1on1", "要点を3つ"));
        assert_eq!(load(&d).unwrap(), vec![t.clone()]);

        let u = update(&d, &t.id, "週次", "決定事項だけ").unwrap();
        assert_eq!(u.id, t.id);
        assert_eq!(load(&d).unwrap(), vec![u]);

        delete(&d, &t.id).unwrap();
        assert!(load(&d).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn errors_use_stable_keys() {
        let d = tmp_dir("errors");
        let msg = |r: Result<CustomTemplate>| r.unwrap_err().to_string();
        assert!(msg(add(&d, " ", "x")).contains("error.template.empty"));
        assert!(msg(add(&d, "x", "\n")).contains("error.template.empty"));
        let markers = "--- End ---\n --- ここまで --- ";
        assert!(msg(add(&d, "x", markers)).contains("error.template.empty"));
        let kept = add(&d, "x", "要点\n--- End ---").unwrap();
        assert_eq!(kept.prompt, "要点");
        delete(&d, &kept.id).unwrap();
        assert!(msg(add(&d, &"名".repeat(41), "x")).contains("error.template.too_long"));
        assert!(msg(add(&d, "x", &"a".repeat(4001))).contains("error.template.too_long"));
        add(&d, &"名".repeat(40), &"a".repeat(4000)).unwrap();
        assert!(msg(update(&d, "custom:none", "x", "y")).contains("error.template.not_found"));
        let del = delete(&d, "custom:none").unwrap_err().to_string();
        assert!(del.contains("error.template.not_found"));
        for i in 1..MAX_TEMPLATES {
            add(&d, &format!("t{i}"), "p").unwrap();
        }
        assert!(msg(add(&d, "one more", "p")).contains("error.template.too_many"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_missing_templates_are_added() {
        let d = tmp_dir("missing");
        let kept = add(&d, "週次", "決定事項だけ").unwrap();
        let t = |id: &str, name: &str, prompt: &str| CustomTemplate {
            id: id.into(),
            name: name.into(),
            prompt: prompt.into(),
        };
        let new = t("custom:new", "1on1", "要点を3つ");
        let twin = t("custom:twin", "週次", "決定事項だけ");
        let from = [
            t(&kept.id, "週次", "changed in the backup"),
            twin.clone(),
            new.clone(),
            new.clone(),
            t("minutes", "x", "the id of a built-in one"),
            t("custom:long", &"名".repeat(41), "x"),
        ];
        assert_eq!(add_missing(&d, &from).unwrap(), (2, 0));
        assert_eq!(load(&d).unwrap(), [kept, twin, new]);
        // No more than fit.
        let many: Vec<_> = (0..MAX_TEMPLATES)
            .map(|i| t(&format!("custom:{i}"), &format!("t{i}"), "p"))
            .collect();
        let (fit, left) = missing(&load(&d).unwrap(), &many);
        assert_eq!((fit.len(), left), (MAX_TEMPLATES - 3, 3));
        assert_eq!(add_missing(&d, &many).unwrap(), (MAX_TEMPLATES - 3, 3));
        assert_eq!(load(&d).unwrap().len(), MAX_TEMPLATES);
        // A damaged file is an error only when there is something to add.
        std::fs::write(d.join(FILE), "{").unwrap();
        assert!(add_missing(&d, &many).is_err());
        add_missing(&d, &[]).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn concurrent_adds_keep_every_template() {
        let d = tmp_dir("concurrent");
        let dir = d.as_path();
        let ids: Vec<String> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8)
                .map(|i| s.spawn(move || add(dir, &format!("t{i}"), "p").unwrap().id))
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let saved = load(&d).unwrap();
        assert_eq!(saved.len(), ids.len());
        assert!(ids.iter().all(|id| saved.iter().any(|t| &t.id == id)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_save_has_a_stable_key_and_leaves_no_temp_file() {
        let d = tmp_dir("save-failed");
        // The data directory does not exist, so the temp file cannot be created.
        let missing = d.join("missing");
        let err = add(&missing, "x", "y").unwrap_err().to_string();
        assert!(err.contains("error.template.save_failed: "), "{err}");
        // The temp file is written, then the rename onto a directory fails.
        std::fs::create_dir(d.join(FILE)).unwrap();
        let err = save(&d, &[]).unwrap_err().to_string();
        assert!(err.contains("error.template.save_failed: "), "{err}");
        assert!(!d.join("summary_templates.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unparsable_file_is_an_error_and_is_kept() {
        let d = tmp_dir("broken");
        std::fs::write(d.join(FILE), "{not json").unwrap();
        let err = load(&d).unwrap_err().to_string();
        assert!(err.contains("error.template.unreadable: "), "{err}");
        assert!(add(&d, "x", "y").is_err());
        assert_eq!(std::fs::read_to_string(d.join(FILE)).unwrap(), "{not json");
        let _ = std::fs::remove_dir_all(&d);
    }
}
