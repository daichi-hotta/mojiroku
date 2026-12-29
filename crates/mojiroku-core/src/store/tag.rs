//! Tags that the user puts on recordings (schema v20), to filter the history by them. No AI and no MCP
//! client gets them. The Markdown for Obsidian has them in its front matter.
use std::collections::HashMap;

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

/// `(key, name)` of a tag as typed, or `None` for an empty one.
fn clean_tag(tag: &str) -> Option<(String, String)> {
    let name = clean_name(tag);
    // Typed as in other apps. All at once, or a second cleaning would find another tag.
    let name = name.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '#' | '＃'));
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then(|| (name_key(&name), name))
}

impl SqliteStore {
    /// Puts one tag on a recording or takes it off, and returns all of them. One at a time, because the page
    /// of the recording and the history can both change them. A tag that another recording has in another
    /// spelling (「ＡＢＣ」 and "abc") takes that one, so that both are under one filter.
    pub fn set_tag(&self, recording_id: &str, tag: &str, on: bool) -> Result<Vec<String>> {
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
        if let Some((key, name)) = clean_tag(tag) {
            if on {
                add(&tx, recording_id, &key, name)?;
            } else {
                tx.execute(
                    "DELETE FROM recording_tags WHERE recording_id = ?1 AND key = ?2",
                    params![recording_id, key],
                )?;
            }
        }
        let names = tags_of(&tx, recording_id)?;
        tx.commit()?;
        Ok(names)
    }

    /// The tags of a recording in their order.
    pub fn tags(&self, recording_id: &str) -> Result<Vec<String>> {
        tags_of(&self.conn(), recording_id)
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

/// Does nothing when the recording has the tag.
fn add(conn: &Connection, recording_id: &str, key: &str, name: String) -> Result<()> {
    if name.chars().count() > MAX_TAG_CHARS {
        return Err(CoreError::Db("error.tag.too_long".into()));
    }
    let (has, count, next): (bool, usize, i64) = conn.query_row(
        "SELECT COALESCE(MAX(key = ?2), 0), COUNT(*), COALESCE(MAX(idx), -1) + 1
         FROM recording_tags WHERE recording_id = ?1",
        params![recording_id, key],
        |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get(2)?)),
    )?;
    if has {
        return Ok(());
    }
    if count >= MAX_TAGS {
        return Err(CoreError::Db("error.tag.too_many".into()));
    }
    let used: Option<String> = conn
        .query_row(
            "SELECT name FROM recording_tags WHERE key = ?1 LIMIT 1",
            params![key],
            |r| r.get(0),
        )
        .optional()?;
    conn.execute(
        "INSERT INTO recording_tags (recording_id, key, idx, name) VALUES (?1, ?2, ?3, ?4)",
        params![recording_id, key, next, used.unwrap_or(name)],
    )?;
    Ok(())
}

fn tags_of(conn: &Connection, recording_id: &str) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT name FROM recording_tags WHERE recording_id = ?1 ORDER BY idx")?;
    let names = stmt.query_map(params![recording_id], |r| r.get(0))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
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

    /// One after the other on the recording.
    fn put(s: &SqliteStore, id: &str, tags: &[&str]) -> Vec<String> {
        for tag in tags {
            s.set_tag(id, tag, true).unwrap();
        }
        s.tags(id).unwrap()
    }

    #[test]
    fn tags_are_cleaned_and_share_one_spelling() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s, "a");
        save_recording(&s, "b");
        assert_eq!(
            put(&s, "a", &["#Sales", " 定例 ", "", "sales", "＃価格　 表"]),
            ["Sales", "定例", "価格 表"]
        );
        assert_eq!(put(&s, "b", &["ＳＡＬＥＳ"]), ["Sales"]);
        assert_eq!(s.tags("a").unwrap(), ["Sales", "定例", "価格 表"]);
        assert_eq!(s.list_tags().unwrap()[0], "Sales");
        assert_eq!(s.list_tags().unwrap().len(), 3);
        // The only recording with a tag can change its spelling.
        assert_eq!(s.set_tag("b", "sales", false).unwrap(), [""; 0]);
        assert_eq!(
            s.set_tag("a", "#sales", false).unwrap(),
            ["定例", "価格 表"]
        );
        assert_eq!(put(&s, "a", &["SALES"]), ["定例", "価格 表", "SALES"]);
        assert_eq!(s.set_tag("a", "gone", false).unwrap().len(), 3);
    }

    #[test]
    fn a_stored_tag_is_cleaned_to_itself() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s, "a");
        assert_eq!(put(&s, "a", &["# #Sales", "＃　# 定例"]), ["Sales", "定例"]);
        assert_eq!(s.set_tag("a", "Sales", false).unwrap(), ["定例"]);
        assert_eq!(put(&s, "a", &["# ＃ "]), ["定例"]);
    }

    #[test]
    fn refused_tags_change_nothing() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s, "a");
        put(&s, "a", &["x"]);
        let refused = |tag: &str| s.set_tag("a", tag, true).unwrap_err().to_string();
        assert!(refused(&"あ".repeat(MAX_TAG_CHARS + 1)).ends_with("error.tag.too_long"));
        assert_eq!(s.tags("a").unwrap(), ["x"]);
        for n in 1..MAX_TAGS {
            put(&s, "a", &[&n.to_string()]);
        }
        assert!(refused("one more").ends_with("error.tag.too_many"));
        // One that is there is no more.
        assert_eq!(put(&s, "a", &["X"]).len(), MAX_TAGS);
        let e = s.set_tag("gone", "x", true).unwrap_err().to_string();
        assert!(e.ends_with("error.recording.not_found"));
    }

    #[test]
    fn rows_carry_the_tags_which_go_with_the_recording() {
        let s = SqliteStore::open_in_memory().unwrap();
        save_recording(&s, "a");
        save_recording(&s, "b");
        put(&s, "b", &["2", "1"]);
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
        assert_eq!(put(&s, "a", &["x"]), ["x"]);
    }
}
