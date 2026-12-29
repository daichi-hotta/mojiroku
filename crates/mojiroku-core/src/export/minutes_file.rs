//! Keeps the minutes of a recording as a Markdown file in a folder that the user chose (ADR-0092).
//!
//! The folder is the user's own. Nothing here deletes a file or writes over one that somebody changed.
use crate::store::MinutesFile;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// File systems allow 255 bytes. This leaves room for " (12).md".
const MAX_STEM_BYTES: usize = 200;

/// What [`save`] did.
#[derive(Debug, PartialEq)]
pub enum Saved {
    /// The file to remember for the next time.
    Written(MinutesFile),
    /// The folder already has this text, or the file is no longer ours to change.
    Kept,
}

fn hash(content: &[u8]) -> String {
    format!("{:x}", Sha256::digest(content))
}

/// "Title_2026-12-29", without what a file system or a shell of a PC refuses in a name.
fn stem(title: Option<&str>, created_at: &str) -> String {
    let date: String = created_at.chars().take(10).collect();
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                c if c.is_control() => '_',
                c => c,
            })
            .collect()
    };
    let title = clean(title.unwrap_or_default());
    // A dot in front would hide the file.
    let title = title.trim().trim_start_matches('.').trim_start();
    let mut name = String::new();
    for c in if title.is_empty() { "mojiroku" } else { title }.chars() {
        if name.len() + c.len_utf8() > MAX_STEM_BYTES {
            break;
        }
        name.push(c);
    }
    format!("{}_{}", name.trim_end(), clean(&date))
}

/// Whether `name` is `stem` with the number that [`free_name`] may have added.
fn is_name_of(name: &str, stem: &str) -> bool {
    // A name that differs only in capitals is the same file on most disks.
    let (name, stem) = (name.to_lowercase(), stem.to_lowercase());
    let Some(rest) = name
        .strip_prefix(&stem)
        .and_then(|rest| rest.strip_suffix(".md"))
    else {
        return false;
    };
    rest.is_empty()
        || rest
            .strip_prefix(" (")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn names(stem: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(format!("{stem}.md")).chain((2..1000).map(move |n| format!("{stem} ({n}).md")))
}

/// Whether the file is still exactly what the app wrote. A link is not: it leads to another file.
fn is_unchanged(path: &Path, known: &MinutesFile) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(hash(&fs::read(path)?) == known.sha256),
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Writes beside `dest` first, so that a full disk leaves the old file as it was.
fn replace(dest: &Path, content: &str) -> io::Result<()> {
    let tmp = dest.with_file_name(format!(".mojiroku-{}.tmp", uuid::Uuid::new_v4()));
    let written = (|| {
        let mut file = fs::File::create_new(&tmp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, dest)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// Creates a file under the first name that nobody uses.
fn create(folder: &Path, stem: &str, content: &str) -> io::Result<String> {
    for name in names(stem) {
        let path = folder.join(&name);
        match fs::File::create_new(&path) {
            Ok(mut file) => {
                let written = file
                    .write_all(content.as_bytes())
                    .and_then(|()| file.sync_all());
                drop(file);
                if let Err(e) = written {
                    let _ = fs::remove_file(&path); // made just now, by us
                    return Err(e);
                }
                return Ok(name);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// The name for a file that is still ours: the title may have changed since it was written.
/// It keeps the old name when it cannot have the new one.
fn follow_title(folder: &Path, known: &str, stem: &str) -> String {
    if !is_name_of(known, stem) {
        let free = names(stem).find(|name| fs::symlink_metadata(folder.join(name)).is_err());
        if let Some(name) = free {
            if fs::rename(folder.join(known), folder.join(&name)).is_ok() {
                return name;
            }
        }
    }
    known.to_string()
}

/// Brings the file of a recording up to date. `known` is what the last call returned for it.
///
/// With `new_minutes` a recording without a file gets one, and one whose file was changed by hand gets
/// another beside it. Otherwise only a file that is still ours is updated.
pub fn save(
    folder: &Path,
    known: Option<&MinutesFile>,
    title: Option<&str>,
    created_at: &str,
    content: &str,
    new_minutes: bool,
) -> io::Result<Saved> {
    let sha256 = hash(content.as_bytes());
    let folder_name = folder.to_string_lossy().into_owned();
    let known = known.filter(|k| k.folder == folder_name);
    // Also when the user moved or deleted the file: the same text does not come back.
    if known.is_some_and(|k| k.sha256 == sha256) {
        return Ok(Saved::Kept);
    }
    if known.is_none() && !new_minutes {
        return Ok(Saved::Kept);
    }
    // A disk that is not connected must not look like a file that the user deleted.
    if !fs::metadata(folder)?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let stem = stem(title, created_at);
    let ours = match known {
        Some(k) if is_unchanged(&folder.join(&k.name), k)? => Some(k),
        _ => None,
    };
    let name = match ours {
        Some(k) => {
            replace(&folder.join(&k.name), content)?;
            follow_title(folder, &k.name, &stem)
        }
        None if new_minutes => create(folder, &stem, content)?,
        None => return Ok(Saved::Kept),
    };
    Ok(Saved::Written(MinutesFile {
        folder: folder_name,
        name,
        sha256,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: &str = "2026-12-29T10:00:00+09:00";

    fn put(
        dir: &Path,
        known: &mut Option<MinutesFile>,
        title: &str,
        text: &str,
        new: bool,
    ) -> bool {
        match save(dir, known.as_ref(), Some(title), DAY, text, new).unwrap() {
            Saved::Written(file) => {
                *known = Some(file);
                true
            }
            Saved::Kept => false,
        }
    }

    fn files(dir: &Path) -> Vec<(String, String)> {
        let mut all: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .map(|p| {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                (name, fs::read_to_string(p).unwrap())
            })
            .collect();
        all.sort();
        all
    }

    fn pair(name: &str, text: &str) -> (String, String) {
        (name.into(), text.into())
    }

    #[test]
    fn one_file_follows_its_recording() {
        let dir = tempfile::tempdir().unwrap();
        let mut known = None;
        // Nothing appears before there are minutes.
        assert!(!put(dir.path(), &mut known, "定例", "a", false));
        assert!(files(dir.path()).is_empty());
        assert!(put(dir.path(), &mut known, "定例", "a", true));
        assert!(put(dir.path(), &mut known, "定例", "b", false));
        assert_eq!(files(dir.path()), [pair("定例_2026-12-29.md", "b")]);
        // The title that the AI gives comes after the minutes.
        assert!(put(dir.path(), &mut known, "価格の相談", "c", false));
        assert_eq!(files(dir.path()), [pair("価格の相談_2026-12-29.md", "c")]);
        assert!(!put(dir.path(), &mut known, "価格の相談", "c", true));
    }

    #[test]
    fn files_of_others_stay_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("A_2026-12-29.md"), "mine").unwrap();
        let mut known = None;
        assert!(put(dir.path(), &mut known, "A", "a", true));
        // A second number is still the same name, so the file does not move.
        assert!(put(dir.path(), &mut known, "A", "b", true));
        fs::write(dir.path().join("B_2026-12-29.md"), "mine too").unwrap();
        assert!(put(dir.path(), &mut known, "B", "c", false));
        assert_eq!(
            files(dir.path()),
            [
                pair("A_2026-12-29.md", "mine"),
                pair("B_2026-12-29 (2).md", "c"),
                pair("B_2026-12-29.md", "mine too"),
            ]
        );
    }

    #[test]
    fn a_file_changed_by_hand_is_kept_and_new_minutes_get_their_own() {
        let dir = tempfile::tempdir().unwrap();
        let mut known = None;
        put(dir.path(), &mut known, "A", "a", true);
        fs::write(dir.path().join("A_2026-12-29.md"), "a, and my words").unwrap();
        assert!(!put(dir.path(), &mut known, "A", "b", false));
        assert!(!put(dir.path(), &mut known, "B", "b", false));
        assert!(put(dir.path(), &mut known, "A", "b", true));
        assert_eq!(
            files(dir.path()),
            [
                pair("A_2026-12-29 (2).md", "b"),
                pair("A_2026-12-29.md", "a, and my words"),
            ]
        );
    }

    #[test]
    fn a_deleted_file_comes_back_only_with_new_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let mut known = None;
        put(dir.path(), &mut known, "A", "a", true);
        fs::remove_file(dir.path().join("A_2026-12-29.md")).unwrap();
        assert!(!put(dir.path(), &mut known, "A", "a", true));
        assert!(!put(dir.path(), &mut known, "A", "b", false));
        assert!(files(dir.path()).is_empty());
        assert!(put(dir.path(), &mut known, "A", "b", true));
        assert_eq!(files(dir.path()), [pair("A_2026-12-29.md", "b")]);
    }

    #[test]
    fn a_missing_folder_is_an_error_and_is_not_made() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("disk");
        assert!(save(&gone, None, None, DAY, "a", true).is_err());
        assert!(!gone.exists());
        // The file of another folder says nothing about this one.
        let mut known = None;
        put(dir.path(), &mut known, "A", "a", true);
        fs::create_dir(&gone).unwrap();
        assert!(!put(&gone, &mut known.clone(), "A", "b", false));
        assert!(put(&gone, &mut known, "A", "a", true));
        assert_eq!(files(&gone), [pair("A_2026-12-29.md", "a")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let mut known = None;
        put(dir.path(), &mut known, "A", "a", true);
        let ours = dir.path().join("A_2026-12-29.md");
        let other = dir.path().join("other.txt");
        fs::rename(&ours, &other).unwrap();
        std::os::unix::fs::symlink(&other, &ours).unwrap();
        assert!(!put(dir.path(), &mut known, "A", "b", false));
        assert!(put(dir.path(), &mut known, "A", "b", true));
        assert_eq!(fs::read_to_string(&other).unwrap(), "a");
    }

    #[test]
    fn names_work_on_every_system() {
        for (title, expected) in [
            (
                Some("a/b\\c:d*e?f\"g<h>i|j\nk"),
                "a_b_c_d_e_f_g_h_i_j_k_2026-12-29",
            ),
            (Some(" ../.. "), "_.._2026-12-29"),
            (Some(".hidden "), "hidden_2026-12-29"),
            (Some(" . "), "mojiroku_2026-12-29"),
            (None, "mojiroku_2026-12-29"),
        ] {
            assert_eq!(stem(title, DAY), expected);
        }
        let long = stem(Some(&"議".repeat(300)), DAY);
        assert!(long.len() + " (999).md".len() <= 255, "{}", long.len());
        assert!(long.ends_with("議_2026-12-29"));
    }
}
