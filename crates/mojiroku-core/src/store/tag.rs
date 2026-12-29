//! Tags that the user puts on recordings (schema v20), to filter the history by them. No AI and no MCP
//! client gets them. The Markdown for Obsidian has them in its front matter.
use std::collections::{HashMap, HashSet};

use super::participant::{clean_name, name_key};
use super::*;

pub(super) const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS recording_tags (
  recording_id TEXT    NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  key          TEXT    NOT NULL,
  idx          INTEGER NOT NULL,
  name         TEXT    NOT NULL,
  PRIMARY KEY (recording_id, key)
);
CREATE INDEX IF NOT EXISTS idx_recording_tags_key ON recording_tags(key);
"#;

/// Most tags of a recording.
const MAX_TAGS: usize = 10;
/// Most characters of a tag.
const MAX_TAG_CHARS: usize = 30;

/// `(key, name)` of each tag, without empty ones and repeats. The first spelling stays.
fn clean_tags(tags: &[String]) -> Result<Vec<(String, String)>> {
    let mut seen = HashSet::new();
    let mut cleaned = Vec::new();
    for tag in tags {
        let name = clean_name(tag);
        // Typed as in other apps.
        let name = name.trim_start_matches(['#', '＃']);
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            continue;
        }
        if name.chars().count() > MAX_TAG_CHARS {
            return Err(CoreError::Db("error.tag.too_long".into()));
        }
        let key = name_key(&name);
        if seen.insert(key.clone()) {
            cleaned.push((key, name));
        }
    }
    if cleaned.len() > MAX_TAGS {
        return Err(CoreError::Db("error.tag.too_many".into()));
    }
    Ok(cleaned)
}

impl SqliteStore {
    /// Replaces the tags of a recording and returns them. A tag that another recording has in another
    /// spelling (「ＡＢＣ」 and "abc") takes that one, so that both are under one filter.
    pub fn set_tags(&self, recording_id: &str, tags: &[String]) -> Result<Vec<String>> {
        let tags = clean_tags(tags)?;
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM recordings WHERE id = ?1)",
            params![recording_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(CoreError::Db("error.recording.not_found".into()));
        }
        tx.execute(
            "DELETE FROM recording_tags WHERE recording_id = ?1",
            params![recording_id],
        )?;
        let mut names = Vec::new();
        for (idx, (key, name)) in tags.into_iter().enumerate() {
            let used: Option<String> = tx
                .query_row(
                    "SELECT name FROM recording_tags WHERE key = ?1 LIMIT 1",
                    params![key],
                    |r| r.get(0),
                )
                .optional()?;
            let name = used.unwrap_or(name);
            tx.execute(
                "INSERT INTO recording_tags (recording_id, key, idx, name) VALUES (?1, ?2, ?3, ?4)",
                params![recording_id, key, idx as i64, name],
            )?;
            names.push(name);
        }
        tx.commit()?;
        Ok(names)
    }

    /// The tags of a recording in their order.
    pub fn tags(&self, recording_id: &str) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT name FROM recording_tags WHERE recording_id = ?1 ORDER BY idx")?;
        let names = stmt.query_map(params![recording_id], |r| r.get(0))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }

    /// Every tag in use, the most used first.
    pub fn list_tags(&self) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT MIN(name) FROM recording_tags GROUP BY key ORDER BY COUNT(*) DESC, key",
        )?;
        let names = stmt.query_map([], |r| r.get(0))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }
}

/// The tags of all recordings, for the rows of the history.
pub(super) fn all_tags(conn: &Connection) -> Result<HashMap<String, Vec<String>>> {
    let mut stmt =
        conn.prepare("SELECT recording_id, name FROM recording_tags ORDER BY recording_id, idx")?;
    let mut rows = stmt.query([])?;
    let mut all: HashMap<String, Vec<String>> = HashMap::new();
    while let Some(r) = rows.next()? {
        all.entry(r.get(0)?).or_default().push(r.get(1)?);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save_recording(store: &SqliteStore, id: &str) {
        let rec = Recording {
            id: id.into(),
            source_type: SourceType::Mic,
            title: None,
            duration_ms: 0,
            sample_rate: 16000,
            created_at: "2026-12-29T00:00:00Z".into(),
        };
        let transcript = Transcript {
            language: None,
            segments: vec![],
        };
        store.save_recording(&rec, &transcript, &[]).unwrap();
    }

    fn set(s: &SqliteStore, id: &str, tags: &[&str]) -> Vec<String> {
        let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
        s.set_tags(id, &tags).unwrap()
    }

    #[test]
    fn tags_are_cleaned_and_share_one_spelling() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s, "a");
        save_recording(&s, "b");
        assert_eq!(
            set(&s, "a", &["#Sales", " 定例 ", "", "sales", "＃価格　 表"]),
            ["Sales", "定例", "価格 表"]
        );
        assert_eq!(set(&s, "b", &["ＳＡＬＥＳ"]), ["Sales"]);
        assert_eq!(s.tags("a").unwrap(), ["Sales", "定例", "価格 表"]);
        assert_eq!(s.list_tags().unwrap()[0], "Sales");
        assert_eq!(s.list_tags().unwrap().len(), 3);
        // The only recording with a tag can change its spelling.
        assert_eq!(set(&s, "b", &[]), [""; 0]);
        assert_eq!(set(&s, "a", &["SALES"]), ["SALES"]);
        assert_eq!(s.list_tags().unwrap(), ["SALES"]);
    }

    #[test]
    fn refused_tags_change_nothing() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s, "a");
        set(&s, "a", &["x"]);
        let long = vec!["あ".repeat(MAX_TAG_CHARS + 1)];
        let many: Vec<String> = (0..=MAX_TAGS).map(|n| n.to_string()).collect();
        for (tags, error) in [(long, "error.tag.too_long"), (many, "error.tag.too_many")] {
            let e = s.set_tags("a", &tags).unwrap_err().to_string();
            assert!(e.ends_with(error), "{e}");
        }
        assert_eq!(s.tags("a").unwrap(), ["x"]);
        let e = s.set_tags("gone", &[]).unwrap_err().to_string();
        assert!(e.ends_with("error.recording.not_found"));
    }

    #[test]
    fn rows_carry_the_tags_which_go_with_the_recording() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s, "a");
        save_recording(&s, "b");
        set(&s, "b", &["2", "1"]);
        let tags = |s: &SqliteStore| {
            let mut rows = s.list_recording_rows().unwrap();
            rows.sort_by(|x, y| x.recording.id.cmp(&y.recording.id));
            rows.into_iter().map(|r| r.tags).collect::<Vec<_>>()
        };
        assert_eq!(tags(&s), [vec![], vec!["2".to_string(), "1".into()]]);
        s.delete_recording("b").unwrap();
        assert!(s.list_tags().unwrap().is_empty());
    }

    #[test]
    fn migration_from_v19_adds_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        {
            let s = SqliteStore::open(&path).unwrap();
            save_recording(&s, "a");
            s.set_note("a", "メモ").unwrap();
            s.conn()
                .execute_batch("DROP TABLE recording_tags; PRAGMA user_version=19;")
                .unwrap();
        }
        let s = SqliteStore::open(&path).unwrap();
        assert_eq!(s.note("a").unwrap(), "メモ");
        assert_eq!(set(&s, "a", &["x"]), ["x"]);
    }
}
