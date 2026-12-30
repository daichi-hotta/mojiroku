//! Search history with FTS5 trigrams and a LIKE fallback, then the names, the summaries and the notes of the user.
use super::participant::name_key;
use super::*;
use crate::summarize::is_template_line;

/// Characters of a summary shown on each side of the match.
const SNIPPET_CONTEXT: usize = 20;

impl SqliteStore {
    /// Search titles, transcripts, names of people, summaries and notes, returning each recording once.
    /// Recordings found by a name follow those found by title or transcript. Then come those found only
    /// by a summary, and those found only by the user's note at the end. These groups are newest first.
    pub fn search_recordings(&self, query: &str) -> Result<Vec<SearchHit>> {
        self.search(&[query], true)
    }

    /// Recordings that match any of the terms, those of the first term first. Then come the
    /// ones where a name matches any term, and at the end those where only a summary does.
    ///
    /// For the MCP server, whose hits go to an AI provider. The names of the participants, which
    /// can come from a calendar, and the notes stay on this computer: neither found nor shown here.
    pub fn search_recordings_any(&self, terms: &[&str]) -> Result<Vec<SearchHit>> {
        self.search(terms, false)
    }

    /// With `private` also in what must not leave this computer: the participants and the notes.
    fn search(&self, terms: &[&str], private: bool) -> Result<Vec<SearchHit>> {
        let terms: Vec<&str> = terms
            .iter()
            .map(|q| q.trim())
            .filter(|q| !q.is_empty())
            .collect();
        let conn = self.conn();
        let mut hits = Vec::new();
        let mut found = std::collections::HashSet::new();
        for q in &terms {
            // Count characters for trigrams with chars().count().
            let part = if q.chars().count() >= 3 {
                search_fts(&conn, q)?
            } else {
                search_like(&conn, q)?
            };
            hits.extend(
                part.into_iter()
                    .filter(|h| found.insert(h.recording.id.clone())),
            );
        }
        add_name_hits(&conn, &terms, private, &mut hits)?;
        for q in &terms {
            add_summary_hits(&conn, q, &mut hits)?;
        }
        if private && table_exists(&conn, "recording_notes")? {
            for q in &terms {
                add_note_hits(&conn, q, &mut hits)?;
            }
        }
        Ok(hits)
    }
}

/// Add the recordings where the name of a speaker, or with `participants` also of a participant,
/// contains one of the terms, newest first. The automatic labels of the speakers (`speakers.label`) do not count.
fn add_name_hits(
    conn: &Connection,
    terms: &[&str],
    participants: bool,
    hits: &mut Vec<SearchHit>,
) -> Result<()> {
    let terms: Vec<Vec<char>> = terms
        .iter()
        .map(|q| compared(q))
        .filter(|q| !q.is_empty())
        .collect();
    // The MCP server also opens databases of older versions, which have fewer tables.
    let mut sources = Vec::new();
    if table_exists(conn, "speakers")? {
        sources.push(
            "SELECT 0 AS part, rowid AS pos, display_name AS name FROM speakers
               WHERE recording_id = ?1 AND display_name IS NOT NULL",
        );
    }
    if participants && table_exists(conn, "recording_participants")? {
        sources.push(
            "SELECT 1 AS part, idx AS pos, name FROM recording_participants
               WHERE recording_id = ?1",
        );
    }
    if sources.is_empty() {
        return Ok(());
    }
    let found: std::collections::HashSet<String> =
        hits.iter().map(|h| h.recording.id.clone()).collect();
    let mut recordings = conn.prepare(
        "SELECT id, source_type, title, duration_ms, sample_rate, created_at
         FROM recordings ORDER BY created_at DESC, id DESC",
    )?;
    let mut names = conn.prepare(&format!(
        "SELECT name FROM ({}) ORDER BY part, pos",
        sources.join(" UNION ALL ")
    ))?;
    let mut rows = recordings.query([])?;
    while let Some(r) = rows.next()? {
        let recording = row_to_recording(r)?;
        if found.contains(&recording.id) {
            continue;
        }
        let mut seen = std::collections::HashSet::new();
        let mut people: Vec<String> = Vec::new();
        for name in names.query_map([&recording.id], |r| r.get::<_, String>(0))? {
            let name = one_line(&name?);
            if !name.is_empty() && seen.insert(compared(&name)) {
                people.push(name);
            }
        }
        // A match has to be inside one name, not across two of the list.
        let matching = terms.iter().find_map(|q| {
            let mut before = 0;
            people.iter().find_map(|name| {
                let place = place_in_name(name, q).map(|(a, b)| (before + a, before + b));
                before += name.chars().count() + SEPARATOR.chars().count();
                place
            })
        });
        if let Some((start, end)) = matching {
            let list: Vec<char> = people.join(SEPARATOR).chars().collect();
            let snippet = marked(&list, start, end);
            hits.push(SearchHit {
                recording,
                snippet,
                in_note: false,
            });
        }
    }
    Ok(())
}

/// Between two names in a snippet.
const SEPARATOR: &str = " · ";

/// The characters that names are compared by, each with the range of characters it stands for. Like
/// `person_key` it does not tell letter case, width and most spaces apart. The space between two words
/// of an alphabet stays, or "ann" would find "Joan Nash".
fn spelling(name: &str) -> Vec<(char, (usize, usize))> {
    let chars: Vec<char> = name.chars().collect();
    let mut out: Vec<(char, (usize, usize))> = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        // A sign such as the dakuten of 「ｶﾞ」 belongs to the letter before it.
        let signs = chars[start + 1..].iter().take_while(|c| is_sign(**c));
        let end = start + 1 + signs.count();
        let letter: String = chars[start..end].iter().collect();
        let key = name_key(&letter);
        if chars[start].is_whitespace() && out.last().is_some_and(|(c, _)| *c != ' ') {
            out.push((' ', (start, end)));
        }
        // The Greek sigma has another form at the end of a word.
        let key = key.chars().map(|c| if c == 'ς' { 'σ' } else { c });
        out.extend(key.map(|c| (c, (start, end))));
        start = end;
    }
    let of_alphabet = |c: Option<&(char, (usize, usize))>| {
        c.is_some_and(|(c, _)| c.is_alphanumeric() && *c < '\u{2E80}')
    };
    let stays = |i: usize| {
        out[i].0 != ' ' || (i > 0 && of_alphabet(out.get(i - 1)) && of_alphabet(out.get(i + 1)))
    };
    (0..out.len())
        .filter(|i| stays(*i))
        .map(|i| out[i])
        .collect()
}

/// The characters of [`spelling`] alone.
fn compared(name: &str) -> Vec<char> {
    spelling(name).into_iter().map(|(c, _)| c).collect()
}

/// Combining marks, the vowels and finals of a Hangul syllable in parts, and the half-width dakuten
/// and handakuten.
fn is_sign(c: char) -> bool {
    matches!(
        c,
        '\u{300}'..='\u{36F}' | '\u{1160}'..='\u{11FF}' | '\u{3099}' | '\u{309A}' | '\u{FF9E}' | '\u{FF9F}'
    )
}

/// The range of characters of the first match in the name. `q` comes from [`spelling`].
fn place_in_name(name: &str, q: &[char]) -> Option<(usize, usize)> {
    let name = spelling(name);
    let at = name
        .windows(q.len())
        .position(|w| w.iter().map(|(c, _)| c).eq(q))?;
    Some((name[at].1 .0, name[at + q.len() - 1].1 .1))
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
        // The headings of the templates are in nearly every recording and say nothing about it.
        let lines = content.lines().filter(|l| !is_template_line(l));
        let lines: Vec<String> = lines.map(plain_line).collect();
        if let Some(snippet) = snippet_around(&one_line(&lines.join(" ")), &q) {
            found.insert(recording.id.clone());
            hits.push(SearchHit {
                recording,
                snippet,
                in_note: false,
            });
        }
    }
    Ok(())
}

/// Add the recordings that only the note of the user matches (Issue #644).
fn add_note_hits(conn: &Connection, q: &str, hits: &mut Vec<SearchHit>) -> Result<()> {
    let q: Vec<char> = one_line(q).chars().map(fold).collect();
    let found: std::collections::HashSet<String> =
        hits.iter().map(|h| h.recording.id.clone()).collect();
    let mut stmt = conn.prepare(
        "SELECT r.id, r.source_type, r.title, r.duration_ms, r.sample_rate, r.created_at, n.content
         FROM recordings r
         JOIN recording_notes n ON n.recording_id = r.id
         ORDER BY r.created_at DESC, r.id DESC",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let recording = row_to_recording(r)?;
        if found.contains(&recording.id) {
            continue;
        }
        if let Some(snippet) = snippet_around(&one_line(&r.get::<_, String>(6)?), &q) {
            hits.push(SearchHit {
                recording,
                snippet,
                in_note: true,
            });
        }
    }
    Ok(())
}

/// One lower-case character for each character, so positions stay the same.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// The text around the first match, see [`marked`]. `q` is folded.
fn snippet_around(text: &str, q: &[char]) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let folded: Vec<char> = chars.iter().copied().map(fold).collect();
    let start = folded.windows(q.len().max(1)).position(|w| w == q)?;
    Some(marked(&chars, start, start + q.len()))
}

/// The characters around `start..end`, marked like `snippet()` of FTS5.
fn marked(chars: &[char], start: usize, end: usize) -> String {
    let from = start.saturating_sub(SNIPPET_CONTEXT);
    let to = (end + SNIPPET_CONTEXT).min(chars.len());
    // Brackets of the text itself would look like the ones around the match.
    let shown = |c: &char| match c {
        '[' => '［',
        ']' => '］',
        c => *c,
    };
    let part = |a: usize, b: usize| chars[a..b].iter().map(shown).collect::<String>();
    let (before, word, after) = (part(from, start), part(start, end), part(end, to));
    let cut = |is_cut: bool| if is_cut { "…" } else { "" };
    let (left, right) = (cut(from > 0), cut(to < chars.len()));
    format!("{left}{before}[{word}]{after}{right}")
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
        // The app does not look for signs inside signs either, so `__init__` in a code span stays.
        if let Some((body, after)) = emphasis(rest).or_else(|| link(rest)) {
            out.push_str(body);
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
            in_note: false,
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
            in_note: false,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{cleanup_db, rec, tmp_db_path, transcript};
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

    /// Give a recording speakers with these `(label, name)` and these participants.
    fn people(s: &SqliteStore, id: &str, speakers: &[(&str, Option<&str>)], guests: &[&str]) {
        for (i, (label, name)) in speakers.iter().enumerate() {
            s.conn()
                .execute(
                    "INSERT INTO speakers (recording_id, speaker_id, label, display_name)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![id, format!("S{}", i + 1), label, name],
                )
                .unwrap();
        }
        let guests: Vec<String> = guests.iter().map(|n| n.to_string()).collect();
        s.set_participants(id, &guests).unwrap();
    }

    #[test]
    fn names_of_speakers_and_participants_are_found() {
        let s = store(&[("r1", "定例", 1)]);
        let speakers = [("相手1", Some("佐藤花子")), ("Speaker 2", None)];
        people(&s, "r1", &speakers, &["Alex Kim", "佐藤花子", "李"]);
        for (q, want) in [
            ("佐藤花", "[佐藤花]子 · Alex Kim · 李"),
            ("花子", "佐藤[花子] · Alex Kim · 李"),
            ("aLEX", "佐藤花子 · [Alex] Kim · 李"),
            ("ki", "佐藤花子 · Alex [Ki]m · 李"),
        ] {
            assert_eq!(found(&s, q), [("r1".to_string(), want.to_string())], "{q}");
        }
        // Neither an automatic label nor the signs between two names.
        for q in ["相手", "相手1", "Speaker", "sp", "·", "子 · A"] {
            assert!(ids(&s, q).is_empty(), "{q}");
        }
    }

    #[test]
    fn names_are_found_in_any_spelling_of_the_same_person() {
        let s = store(&[("r1", "定例", 1)]);
        let speakers = [
            ("相手1", Some("佐藤 花子")),
            ("相手2", Some("ﾔﾏ\u{200B}ｸﾞﾁ")),
        ];
        people(
            &s,
            "r1",
            &speakers,
            &["佐藤花子", "Ａｌｉｃｅ", "Joan Nash"],
        );
        for (q, want) in [
            ("佐藤花子", "佐藤 花子"),
            ("佐藤　花", "佐藤 花"),
            ("ヤマグ", "ﾔﾏ\u{200B}ｸﾞ"),
            ("alice", "Ａｌｉｃｅ"),
            ("n nash", "n Nash"),
        ] {
            let hits = found(&s, q);
            assert_eq!(hits.len(), 1, "{q}");
            let marked = hits[0].1.split(['[', ']']).nth(1);
            assert_eq!(marked, Some(want), "{q}");
        }
        // 김 in parts, as in a file name of macOS, and the two forms of sigma.
        people(
            &s,
            "r1",
            &[],
            &[
                "\u{1100}\u{1175}\u{11B7}",
                "Γιαννης",
                "Alex Kim",
                "Joan Nash",
            ],
        );
        // Both spellings of a name that is there twice are found.
        s.conn()
            .execute("UPDATE speakers SET display_name = 'AlexKim'", [])
            .unwrap();
        for q in ["김", "ΓΙΑΝΝΗΣ", "alex kim", "alexkim"] {
            assert_eq!(ids(&s, q), ["r1"], "{q}");
        }
        // The space between two words counts, and there are no names in signs alone.
        for q in ["ann", "\u{200B}"] {
            assert!(ids(&s, q).is_empty(), "{q:?}");
        }
    }

    #[test]
    fn the_search_for_mcp_neither_finds_nor_shows_participants() {
        let s = store(&[("r1", "定例", 1)]);
        people(&s, "r1", &[("相手1", Some("佐藤花子"))], &["Alex Kim"]);
        assert!(s.search_recordings_any(&["alex"]).unwrap().is_empty());
        let hits = s.search_recordings_any(&["alex", "佐藤"]).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "[佐藤]花子");
    }

    #[test]
    fn note_hits_come_last_newest_first_and_only_in_the_app() {
        let s = store(&[
            ("note1", "定例", 1),
            ("minutes", "定例", 2),
            ("note2", "定例", 3),
        ]);
        add(&s, "minutes", "minutes", "見積もりを送る");
        for id in ["note1", "minutes", "note2"] {
            s.set_note(id, "価格を聞く\n\nABC社の[見積もり]").unwrap();
        }
        for q in ["見積もり", "見積"] {
            assert_eq!(ids(&s, q), ["minutes", "note2", "note1"], "{q}");
        }
        let hits = s.search_recordings("abc").unwrap();
        assert_eq!(hits[0].snippet, "価格を聞く [ABC]社の［見積もり］");
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().all(|h| h.in_note));
        assert!(!s.search_recordings("見積もり").unwrap()[0].in_note);
        assert!(s.search_recordings_any(&["abc"]).unwrap().is_empty());
        let hits = s.search_recordings_any(&["見積もり", "価格"]).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "[見積もり]を送る");
    }

    #[test]
    fn a_database_of_an_older_version_is_searched_without_the_missing_names() {
        let path = tmp_db_path("search_v14");
        {
            let s = SqliteStore::open(&path).unwrap();
            for (id, title) in [("r1", "予算の件"), ("r2", "日程の件")] {
                let title = Some(title.to_string());
                let recording = Recording { title, ..rec(id) };
                s.save_recording(&recording, &transcript(), &[]).unwrap();
            }
            people(&s, "r2", &[("相手1", Some("予算課の佐藤"))], &[]);
            let old = "DROP TABLE recording_participants; DROP TABLE recording_notes;
                       PRAGMA user_version=14;";
            s.conn().execute_batch(old).unwrap();
        }
        let s = SqliteStore::open_readonly(&path).unwrap();
        assert_eq!(ids(&s, "予算"), ["r1", "r2"]);
        drop(s);
        cleanup_db(&path);
    }

    #[test]
    fn name_hits_come_between_title_and_summary_hits_newest_first() {
        let s = store(&[
            ("title", "田中商事の件", 1),
            ("name1", "定例", 2),
            ("name2", "定例", 3),
            ("minutes", "定例", 4),
        ]);
        people(&s, "title", &[("相手1", Some("田中商事"))], &[]);
        people(&s, "name1", &[("相手1", Some("田中商事"))], &[]);
        people(&s, "name2", &[], &["田中商事", "鈴木"]);
        for id in ["title", "name1", "minutes"] {
            add(&s, id, "minutes", "田中商事に送る");
        }
        for q in ["田中商", "田中"] {
            assert_eq!(ids(&s, q), ["title", "name2", "name1", "minutes"], "{q}");
        }
        // The order inside the group does not depend on which term a name matches.
        let hits = s.search(&["商事の", "田中商事", "鈴木"], true).unwrap();
        let ids: Vec<_> = hits.iter().map(|h| h.recording.id.as_str()).collect();
        assert_eq!(ids, ["title", "name2", "name1", "minutes"]);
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
    fn template_headings_do_not_match() {
        let s = store(&[("ja", "定例", 1), ("en", "Weekly", 2)]);
        let ja = "# 議事録\n# 決まったこと\nなし\n# やること\n- 送る\n# 話の流れ\n- 00:00 挨拶";
        add(&s, "ja", "minutes", ja);
        let en = "## Decisions:\nNo decisions\n**To-dos**\n- Send it\n# Flow\n- 00:00 Cash flow\n# Budget";
        add(&s, "en", "minutes", en);
        let old = "## # 議題\n**なし**\n# 決定事項\n- **None**\n# 議論の要点\n# ToDo\n# Agenda\n# Key Points";
        add(&s, "ja", "summary", old);
        for q in [
            "議題",
            "議論",
            "決定",
            "none",
            "agenda",
            "key points",
            "決まったこと",
            "やること",
            "話の流れ",
            "議事録",
            "なし",
            "decision",
            "to-dos",
        ] {
            assert!(ids(&s, q).is_empty(), "{q}");
        }
        assert_eq!(found(&s, "flow")[0].1, "Send it 00:00 Cash [flow] Budget");
        assert_eq!(ids(&s, "budget"), ["en"]);
    }

    #[test]
    fn code_keeps_its_signs_and_brackets_are_not_marks() {
        let s = store(&[("r1", "定例", 1)]);
        add(&s, "r1", "minutes", "- [要確認] `__init__.py` の[費用]");
        assert_eq!(
            found(&s, "__init__")[0].1,
            "［要確認］ [__init__].py の［費用］"
        );
        assert_eq!(
            found(&s, "[費用")[0].1,
            "［要確認］ __init__.py の[［費用]］"
        );
    }

    #[test]
    fn several_terms_put_all_summary_hits_last() {
        let s = store(&[("a", "雑談", 3), ("b", "予算会議", 2), ("c", "週次の会", 1)]);
        add(&s, "a", "minutes", "週次で話す");
        add(&s, "b", "minutes", "週次で決めた");
        let hits = s.search_recordings_any(&["週次", " ", "予算"]).unwrap();
        let hits: Vec<_> = hits
            .iter()
            .map(|h| (h.recording.id.as_str(), h.snippet.as_str()))
            .collect();
        assert_eq!(hits[0].0, "c");
        assert_eq!((hits[1].0, hits[1].1.contains("週次")), ("b", false));
        assert_eq!(hits[2], ("a", "[週次]で話す"));
        assert!(s.search_recordings_any(&[]).unwrap().is_empty());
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
