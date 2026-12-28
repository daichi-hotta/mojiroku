//! Search history with FTS5 trigrams and a LIKE fallback, then the summaries.
use super::*;

/// Characters of a summary shown on each side of the match.
const SNIPPET_CONTEXT: usize = 20;

impl SqliteStore {
    /// Search titles, transcripts and summaries, returning each recording once. Recordings found
    /// only by a summary come last, newest first.
    pub fn search_recordings(&self, query: &str) -> Result<Vec<SearchHit>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn();
        // Count characters for trigrams with chars().count().
        let mut hits = if q.chars().count() >= 3 {
            search_fts(&conn, q)?
        } else {
            search_like(&conn, q)?
        };
        add_summary_hits(&conn, q, &mut hits)?;
        Ok(hits)
    }
}

/// Add the recordings that only a summary matches. Of each template the newest row counts, as in
/// `get_recording_detail`. The words are compared here and not with LIKE, because the stored
/// Markdown can have signs inside the words that the user reads (`**予算**の承認`).
fn add_summary_hits(conn: &Connection, q: &str, hits: &mut Vec<SearchHit>) -> Result<()> {
    let q: Vec<char> = one_line(q).chars().map(fold).collect();
    let mut found: std::collections::HashSet<String> =
        hits.iter().map(|h| h.recording.id.clone()).collect();
    let mut stmt = conn.prepare(
        "SELECT r.id, r.source_type, r.title, r.duration_ms, r.sample_rate, r.created_at, s.content
         FROM recordings r
         JOIN summaries s ON s.recording_id = r.id
         WHERE s.id = (
           SELECT id FROM summaries WHERE recording_id = s.recording_id
             AND template_id = s.template_id
           ORDER BY created_at DESC, id DESC LIMIT 1
         )
         ORDER BY r.created_at DESC, r.id DESC, s.id ASC",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let recording = row_to_recording(r)?;
        if found.contains(&recording.id) {
            continue;
        }
        let content: String = r.get(6)?;
        let lines: Vec<String> = content.lines().map(plain_line).collect();
        if let Some(snippet) = snippet_around(&one_line(&lines.join(" ")), &q) {
            found.insert(recording.id.clone());
            hits.push(SearchHit { recording, snippet });
        }
    }
    Ok(())
}

/// One lower-case character for each character, so positions stay the same.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// The text around the first match, marked like `snippet()` of FTS5. `q` is folded.
fn snippet_around(text: &str, q: &[char]) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let folded: Vec<char> = chars.iter().copied().map(fold).collect();
    let start = folded.windows(q.len().max(1)).position(|w| w == q)?;
    let end = start + q.len();
    let from = start.saturating_sub(SNIPPET_CONTEXT);
    let to = (end + SNIPPET_CONTEXT).min(chars.len());
    let part = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
    let (before, word, after) = (part(from, start), part(start, end), part(end, to));
    let cut = |is_cut: bool| if is_cut { "…" } else { "" };
    let (left, right) = (cut(from > 0), cut(to < chars.len()));
    Some(format!("{left}{before}[{word}]{after}{right}"))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A line without the signs that `frontend/src/lib/markdown.tsx` does not show either.
fn plain_line(line: &str) -> String {
    let mut line = line.trim().to_string();
    if line.starts_with('|') && line.ends_with('|') {
        line = line.replace('|', " ");
    }
    let mut rest = line.trim();
    // A rule (`---`) or the line below a table's head.
    if rest.len() >= 3 && rest.chars().all(|c| "-*_: ".contains(c)) {
        return String::new();
    }
    while let Some(heading) = rest.trim_start_matches('#').strip_prefix(' ') {
        rest = heading.trim_start();
    }
    for sign in ["- ", "* ", "+ ", "・", "•", "[ ] ", "[x] ", "[X] "] {
        rest = rest.strip_prefix(sign).unwrap_or(rest).trim_start();
    }
    plain_inline(rest)
}

/// Remove paired emphasis and code signs and the targets of links. A lone sign is plain text.
fn plain_inline(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some(c) = rest.chars().next() {
        if let Some((body, after)) = emphasis(rest).or_else(|| link(rest)) {
            out.push_str(&plain_inline(body));
            rest = after;
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// The text between the signs at the start and what follows them.
fn emphasis(text: &str) -> Option<(&str, &str)> {
    ["**", "__", "`", "*"].iter().find_map(|sign| {
        let (body, after) = text.strip_prefix(sign)?.split_once(sign)?;
        let spaced = *sign == "*" && body.trim() != body;
        (!body.is_empty() && !body.contains(&sign[..1]) && !spaced).then_some((body, after))
    })
}

/// The label of the link at the start and what follows the link.
fn link(text: &str) -> Option<(&str, &str)> {
    let (label, after) = text.strip_prefix('[')?.split_once(']')?;
    let (target, after) = after.strip_prefix('(')?.split_once(')')?;
    let valid = !label.is_empty() && !target.is_empty() && !target.contains(char::is_whitespace);
    valid.then_some((label, after))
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

#[cfg(test)]
mod tests {
    use super::super::tests::{rec, transcript};
    use super::*;

    /// A store with one recording for each `(id, title, day)`.
    fn store(recordings: &[(&str, &str, u32)]) -> SqliteStore {
        let s = SqliteStore::open_in_memory().unwrap();
        for (id, title, day) in recordings {
            let recording = Recording {
                title: Some(title.to_string()),
                created_at: format!("2026-06-{day:02}T10:00:00Z"),
                ..rec(id)
            };
            s.save_recording(&recording, &transcript(), &[]).unwrap();
        }
        s
    }

    fn add(s: &SqliteStore, id: &str, template: &str, content: &str) {
        let summary = Summary {
            template_id: template.into(),
            content: content.into(),
            action_items: vec![],
            stale: false,
        };
        s.save_summary(id, &summary).unwrap();
    }

    fn found(s: &SqliteStore, q: &str) -> Vec<(String, String)> {
        let hits = s.search_recordings(q).unwrap();
        hits.into_iter()
            .map(|h| (h.recording.id, h.snippet))
            .collect()
    }

    fn ids(s: &SqliteStore, q: &str) -> Vec<String> {
        found(s, q).into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn only_the_newest_row_of_each_template_counts() {
        let s = store(&[("r1", "定例", 1)]);
        add(&s, "r1", "minutes", "交通費の話");
        add(&s, "r1", "summary", "広告費の話");
        add(&s, "r1", "minutes", "会場費の話");
        for (q, n) in [("交通費", 0), ("交通", 0), ("広告費", 1), ("会場", 1)] {
            assert_eq!(ids(&s, q).len(), n, "{q}");
        }
    }

    #[test]
    fn summary_hits_follow_title_hits_newest_first_and_once() {
        let s = store(&[("old", "予算案の件", 1), ("a", "定例", 2), ("b", "定例", 3)]);
        // The title hit has the snippet it had without the summaries.
        let titles = ["予算案", "予算"].map(|q| found(&s, q));
        for id in ["old", "a", "b"] {
            add(&s, id, "minutes", "予算案を決めた");
            add(&s, id, "summary", "予算案の要約");
        }
        for (q, title) in ["予算案", "予算"].iter().zip(titles) {
            assert_eq!(ids(&s, q), ["old", "b", "a"], "{q}");
            assert_eq!(found(&s, q)[..1], title);
        }
    }

    #[test]
    fn snippet_is_one_line_without_markdown() {
        let s = store(&[("r1", "定例", 1)]);
        let text = "## ## 決定\n\n---\n- [ ] **費用**の`見直し`\n\
                    | 項目 | [資料](https://example.com) |\n|---|:-:|\n1. *C#* と 2 * 3";
        add(&s, "r1", "minutes", text);
        let want = "決定 費用の見直し [項目] 資料 1. C# と 2 * 3";
        assert_eq!(found(&s, "項目")[0].1, want);
        assert_eq!(ids(&s, "費用の"), ["r1"]);
        assert_eq!(ids(&s, "c#"), ["r1"]);
        assert!(ids(&s, "**").is_empty());
    }

    #[test]
    fn snippet_is_cut_between_characters() {
        let s = store(&[("r1", "定例", 1)]);
        let (before, after) = ("前".repeat(50), "🍣".repeat(50));
        add(&s, "r1", "minutes", &format!("{before}費用{after}"));
        let (before, after) = ("前".repeat(20), "🍣".repeat(20));
        assert_eq!(found(&s, "費用")[0].1, format!("…{before}[費用]{after}…"));
    }

    #[test]
    fn wildcards_in_the_query_are_plain_characters() {
        let s = store(&[("r1", "定例", 2), ("r2", "定例", 1)]);
        add(&s, "r1", "minutes", r"達成率は 50% で file_name は C:\tmp");
        add(&s, "r2", "minutes", "達成率は 500 で fileXname は C:tmp");
        for q in ["%", "_", r"\", "0%", "50% で", "file_name", r"C:\tmp"] {
            assert_eq!(ids(&s, q), ["r1"], "{q}");
        }
    }
}
