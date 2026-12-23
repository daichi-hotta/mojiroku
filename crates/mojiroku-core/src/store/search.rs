//! Search history with FTS5 trigrams and a LIKE fallback.
use super::*;

impl SqliteStore {
    /// Search titles and transcripts, returning each recording once.
    pub fn search_recordings(&self, query: &str) -> Result<Vec<SearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn();
        // Count characters for trigrams with chars().count().
        if q.chars().count() >= 3 {
            search_fts(&conn, q)
        } else {
            search_like(&conn, q)
        }
    }
}

/// Use FTS5 phrase matching for at least three characters.
fn search_fts(conn: &Connection, q: &str) -> Result<Vec<SearchHit>> {
    // Quote the entire query and double internal quotes for literal phrase matching.
    let match_expr = format!("\"{}\"", q.replace('"', "\"\""));
    let mut stmt = conn.prepare(
        "SELECT r.id, r.source_type, r.title, r.duration_ms, r.sample_rate, r.created_at,
                snippet(rec_fts, 1, '[', ']', '…', 12)
         FROM rec_fts f
         JOIN recordings r ON r.id = f.recording_id
         WHERE rec_fts MATCH ?1
         ORDER BY rank",
    )?;
    let rows = stmt.query_map(params![match_expr], |r| {
        let mut snippet: String = r.get(6)?;
        // Use the title when a title-only hit has an empty body snippet.
        if snippet.is_empty() {
            snippet = r.get::<_, Option<String>>(2)?.unwrap_or_default();
        }
        Ok(SearchHit {
            recording: row_to_recording(r)?,
            snippet,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Fall back to LIKE for one or two characters.
fn search_like(conn: &Connection, q: &str) -> Result<Vec<SearchHit>> {
    let pat = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let mut stmt = conn.prepare(
        "SELECT r.id, r.source_type, r.title, r.duration_ms, r.sample_rate, r.created_at,
                (SELECT s.text FROM segments s
                 WHERE s.recording_id = r.id AND s.text LIKE ?1 ESCAPE '\\'
                 ORDER BY s.idx ASC LIMIT 1)
         FROM recordings r
         WHERE EXISTS (SELECT 1 FROM segments s
                       WHERE s.recording_id = r.id AND s.text LIKE ?1 ESCAPE '\\')
            OR COALESCE(r.title, '') LIKE ?1 ESCAPE '\\'
         ORDER BY r.created_at DESC",
    )?;
    let rows = stmt.query_map(params![pat], |r| {
        let snippet: Option<String> = r.get(6)?;
        let snippet = match snippet {
            Some(s) => s,
            None => r.get::<_, Option<String>>(2)?.unwrap_or_default(), // Title-only hit
        };
        Ok(SearchHit {
            recording: row_to_recording(r)?,
            snippet,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
