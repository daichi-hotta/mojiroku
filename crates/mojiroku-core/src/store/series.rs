//! The earlier meetings of a recurring meeting (Issue #417, part of #38): recordings whose
//! titles differ only by a counter or a date form a series. Read only, from what is saved.
use super::*;
use crate::summarize::{minutes::parse_decisions, DEFAULT_TITLES};

/// How many of the newest recordings of a series the digest reads.
const SESSIONS: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeriesDigest {
    /// The title of the newest recording, as it is stored.
    pub title: String,
    pub total: usize,
    /// The newest [`SESSIONS`], newest first.
    pub sessions: Vec<SeriesSession>,
    /// From the newest minutes of each session, in the order of `sessions`.
    pub decisions: Vec<SeriesDecision>,
    pub open_items: Vec<OpenActionItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeriesSession {
    pub recording_id: String,
    pub title: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeriesDecision {
    pub recording_id: String,
    pub text: String,
}

/// The length of a counter or date at the start of `s` (`第12回`, `#12`, `12/3`, `12月3日`,
/// `2026-12-03`, `2026/12/3`, also in round brackets). A bare number is none.
fn affix_len(s: &[char]) -> Option<usize> {
    if s.first() == Some(&'(') {
        let n = affix_len(&s[1..])?;
        return (s.get(n + 1) == Some(&')')).then_some(n + 2);
    }
    let digits = |at: usize| s.iter().skip(at).take_while(|c| c.is_ascii_digit()).count();
    // `sep` at `at`, then digits: the end of those digits.
    let then = |at: usize, sep: char| {
        (s.get(at) == Some(&sep) && digits(at + 1) > 0).then(|| at + 1 + digits(at + 1))
    };
    let end_with = |n: Option<usize>, c: char| n.filter(|&n| s.get(n) == Some(&c)).map(|n| n + 1);
    match s.first()? {
        '第' => end_with(then(0, '第'), '回'),
        '#' => then(0, '#'),
        c if c.is_ascii_digit() => {
            let n = digits(0);
            if let Some(m) = then(n, '-') {
                return then(m, '-');
            }
            if let Some(m) = then(n, '月') {
                return end_with(Some(m), '日');
            }
            then(n, '/').map(|m| then(m, '/').unwrap_or(m))
        }
        _ => None,
    }
}

/// The series key of a title: case, full-width ASCII and the number of spaces ignored, and
/// the counters and dates at either end left out. `None` when nothing or a default is left.
pub fn series_key(title: &str) -> Option<String> {
    let folded: String = title
        .chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect();
    let mut key = folded
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    loop {
        let s: Vec<char> = key.trim().chars().collect();
        let rest: String = if let Some(n) = affix_len(&s) {
            s[n..].iter().collect()
        } else if let Some(i) = (0..s.len()).find(|&i| affix_len(&s[i..]) == Some(s.len() - i)) {
            s[..i].iter().collect()
        } else {
            break;
        };
        key = rest;
    }
    let key = key.trim();
    let default = DEFAULT_TITLES.iter().any(|t| t.to_lowercase() == key);
    (!key.is_empty() && !default).then(|| key.to_string())
}

impl SqliteStore {
    /// The decisions and open to-dos of the series that `recording_id` belongs to. `None`
    /// when the recording is unknown or has no series. Reads only the newest minutes of each
    /// session; older versions kept for "Undo" give nothing.
    pub fn series_digest(&self, recording_id: &str) -> Result<Option<SeriesDigest>> {
        let (total, sessions, decisions) = {
            let conn = self.conn();
            let title: Option<Option<String>> = conn
                .query_row(
                    "SELECT title FROM recordings WHERE id = ?1",
                    params![recording_id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(key) = title.flatten().as_deref().and_then(series_key) else {
                return Ok(None);
            };
            let mut stmt = conn.prepare(
                "SELECT id, title, created_at FROM recordings WHERE title IS NOT NULL
                 ORDER BY created_at DESC, id DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(SeriesSession {
                    recording_id: r.get(0)?,
                    title: r.get(1)?,
                    created_at: r.get(2)?,
                })
            })?;
            let mut series = Vec::new();
            for row in rows {
                let row = row?;
                if series_key(&row.title).as_ref() == Some(&key) {
                    series.push(row);
                }
            }
            if series.len() < 2 {
                return Ok(None);
            }
            let total = series.len();
            series.truncate(SESSIONS);
            let mut minutes = conn.prepare(
                "SELECT content FROM summaries WHERE recording_id = ?1 AND template_id = 'minutes'
                 ORDER BY created_at DESC, id DESC LIMIT 1",
            )?;
            let mut decisions = Vec::new();
            for session in &series {
                let content: Option<String> = minutes
                    .query_row(params![session.recording_id], |r| r.get(0))
                    .optional()?;
                for text in parse_decisions(&content.unwrap_or_default()) {
                    let recording_id = session.recording_id.clone();
                    decisions.push(SeriesDecision { recording_id, text });
                }
            }
            (total, series, decisions)
        };
        let mut open_items = self.list_open_action_items()?;
        open_items.retain(|a| sessions.iter().any(|s| s.recording_id == a.recording_id));
        Ok(Some(SeriesDigest {
            title: sessions[0].title.clone(),
            total,
            sessions,
            decisions,
            open_items,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;
    use crate::summarize::{finish_summary, template_by_id};

    #[test]
    fn key_ignores_width_case_spaces_and_counters_at_the_ends() {
        for t in [
            "週次定例",
            "週次定例 第12回 (12/3)",
            "第13回 週次定例",
            "  週次定例　＃１４ ",
            "週次定例（2026/12/3）",
            "2026-12-03 週次定例 12月3日",
            "(第1回)週次定例 #2",
        ] {
            assert_eq!(series_key(t).as_deref(), Some("週次定例"), "{t}");
        }
        for t in ["Weekly  SYNC #3", "ｗｅｅｋｌｙ sync"] {
            assert_eq!(series_key(t).as_deref(), Some("weekly sync"), "{t}");
        }
        assert_eq!(series_key("新規録音 12").as_deref(), Some("新規録音 12"));
        assert_ne!(series_key("新規録音 12"), series_key("新規録音 13"));
        let middle = "定例 第2回 振り返り";
        assert_eq!(series_key(middle).as_deref(), Some(middle));
        for t in ["第3回 (12/3)", " ", "Mac の音声", "RECORDING", "会議 #2"] {
            assert_eq!(series_key(t), None, "{t}");
        }
    }

    fn rec(s: &SqliteStore, id: &str, title: Option<&str>, day: u32) {
        let r = Recording {
            id: id.into(),
            source_type: SourceType::Live,
            title: title.map(Into::into),
            duration_ms: 1000,
            sample_rate: 16000,
            created_at: format!("2026-01-{day:02}T10:00:00Z"),
        };
        s.save_recording(&r, &Transcript::default(), &[]).unwrap();
    }

    fn minutes(s: &SqliteStore, id: &str, content: &str) {
        let summary = finish_summary(&template_by_id("minutes", Lang::Ja), content.into());
        s.save_summary(id, &summary).unwrap();
    }

    #[test]
    fn digest_collects_one_series_only() {
        let s = SqliteStore::open_in_memory().unwrap();
        rec(&s, "a1", Some("週次定例 第1回"), 1);
        rec(&s, "b1", Some("1on1 #1"), 2);
        rec(&s, "a2", Some("第2回 週次定例"), 3);
        rec(&s, "b2", Some("1on1 #2"), 4);
        rec(&s, "x", None, 5);
        minutes(&s, "a1", "# 決定事項\n- 古い形");
        minutes(&s, "a2", "# 決まったこと\n- 戻す前\n\n# やること\n- 消えた");
        minutes(&s, "a2", "# 決まったこと\n- 金曜に出す\n- 告知は来週\n\n# やること\n- 資料（担当: 自分）\n- 署名");
        minutes(&s, "b2", "# 決まったこと\n- 別の話\n\n# やること\n- 別件");
        s.set_action_item_done("a2", "minutes", 1, "署名", true)
            .unwrap();

        let d = s.series_digest("a1").unwrap().unwrap();
        assert_eq!((d.title.as_str(), d.total), ("第2回 週次定例", 2));
        let ids: Vec<_> = d.sessions.iter().map(|x| x.recording_id.as_str()).collect();
        assert_eq!(ids, ["a2", "a1"]);
        assert_eq!(d.sessions[1].created_at, "2026-01-01T10:00:00Z");
        let decisions: Vec<_> = d
            .decisions
            .iter()
            .map(|x| (&*x.recording_id, &*x.text))
            .collect();
        let expected = [("a2", "金曜に出す"), ("a2", "告知は来週"), ("a1", "古い形")];
        assert_eq!(decisions, expected);
        assert_eq!(d.open_items.len(), 1);
        assert_eq!(d.open_items[0].text, "資料");
        assert_eq!(d.open_items[0].assignee.as_deref(), Some("自分"));

        assert_eq!(s.series_digest("b1").unwrap().unwrap().title, "1on1 #2");
        assert_eq!(s.series_digest("x").unwrap(), None);
        assert_eq!(s.series_digest("nope").unwrap(), None);
    }

    #[test]
    fn digest_reads_the_newest_twelve_and_counts_all() {
        let s = SqliteStore::open_in_memory().unwrap();
        for day in 1..=14 {
            let id = format!("r{day:02}");
            rec(&s, &id, Some(&format!("定例 第{day}回")), day);
            minutes(&s, &id, &format!("# やること\n- 宿題{day}"));
        }
        rec(&s, "solo", Some("定例じゃない"), 20);
        let d = s.series_digest("r01").unwrap().unwrap();
        let shape = (d.title.as_str(), d.total, d.sessions.len());
        assert_eq!(shape, ("定例 第14回", 14, 12));
        assert_eq!(d.sessions[11].recording_id, "r03");
        assert_eq!(d.open_items.len(), 12);
        assert_eq!(d.open_items[0].text, "宿題14");
        assert_eq!(s.series_digest("solo").unwrap(), None);
    }
}
