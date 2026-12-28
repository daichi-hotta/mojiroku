//! The earlier meetings of a recurring meeting (Issue #417, part of #38): recordings whose
//! titles differ only by a counter or a date form a series. Read only, from what is saved.
use super::*;
use crate::summarize::{
    minutes::parse_decisions, names::without_meeting_labels, source_line::source_line,
    DEFAULT_TITLES,
};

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

/// What a recorder calls its files (`REC_20261203`, `Voice Memo 12/3`): no series, like a
/// default title.
const RECORDER_NAMES: [&str; 12] = [
    "rec",
    "audio",
    "voice",
    "voice memo",
    "memo",
    "zoom",
    "gmt",
    "new recording",
    "新規録音",
    "ボイスメモ",
    "音声",
    "メモ",
];

/// Left out with a counter or date between it and the title (`定例_2026-12-03`).
const SEPARATORS: [char; 6] = ['_', '-', '・', ':', '|', '/'];

/// The length of a weekday in round brackets at the start of `s`, after an optional space
/// (`(水)`, ` (wed)`). 0 when there is none.
fn weekday_len(s: &[char]) -> usize {
    const DAYS: [&str; 14] = [
        "月", "火", "水", "木", "金", "土", "日", "mon", "tue", "wed", "thu", "fri", "sat", "sun",
    ];
    let at = usize::from(s.first() == Some(&' '));
    if s.get(at) != Some(&'(') {
        return 0;
    }
    let word: String = s[at + 1..].iter().take_while(|&&c| c != ')').collect();
    let n = word.chars().count();
    let closed = s.get(at + 1 + n) == Some(&')');
    if closed && DAYS.contains(&word.as_str()) {
        at + n + 2
    } else {
        0
    }
}

/// The length of a counter or date at the start of `s` (`第12回`, `#12`, `12/3`, `12月3日`,
/// `2026年12月3日`, `2026-12-03`, `2026/12/3`, `2026.12.03`, `20261203`, also in round or
/// square brackets). A date takes the weekday after it. A bare number is none.
fn affix_len(s: &[char]) -> Option<usize> {
    let close = match s.first() {
        Some('(') => Some(')'),
        Some('[') => Some(']'),
        Some('【') => Some('】'),
        _ => None,
    };
    if let Some(close) = close {
        let n = affix_len(&s[1..])?;
        let n = (s.get(n + 1) == Some(&close)).then_some(n + 2)?;
        return Some(n + weekday_len(&s[n..]));
    }
    let digits = |at: usize| s.iter().skip(at).take_while(|c| c.is_ascii_digit()).count();
    // `sep` at `at`, then digits: the end of those digits.
    let then = |at: usize, sep: char| {
        (s.get(at) == Some(&sep) && digits(at + 1) > 0).then(|| at + 1 + digits(at + 1))
    };
    let end_with = |n: Option<usize>, c: char| n.filter(|&n| s.get(n) == Some(&c)).map(|n| n + 1);
    // `月`, digits and `日` after a month that ends at `m`.
    let month_day = |m: usize| end_with(then(m, '月'), '日');
    let number = |from: usize, to: usize| {
        let n: String = s[from..to].iter().collect();
        n.parse::<u32>().unwrap_or(0)
    };
    let date = match s.first()? {
        '第' => return end_with(then(0, '第'), '回'),
        '#' => return then(0, '#'),
        c if c.is_ascii_digit() => {
            let n = digits(0);
            let eight =
                n == 8 && (1..=12).contains(&number(4, 6)) && (1..=31).contains(&number(6, 8));
            if let Some(m) = then(n, '-') {
                then(m, '-')
            } else if let Some(m) = then(n, '年') {
                month_day(m)
            } else if n == 4 && s.get(n) == Some(&'.') {
                then(n, '.').and_then(|m| then(m, '.'))
            } else if eight {
                Some(8)
            } else if s.get(n) == Some(&'月') {
                month_day(n)
            } else {
                then(n, '/').map(|m| then(m, '/').unwrap_or(m))
            }
        }
        _ => None,
    }?;
    Some(date + weekday_len(&s[date..]))
}

/// The series key of a title: case, full-width ASCII and the number of spaces ignored, and
/// the counters and dates at either end left out with their separators. `None` when nothing,
/// a default title or a recorder's file name is left.
pub fn series_key(title: &str) -> Option<String> {
    let folded: String = title
        .chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect();
    let whole = folded
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut key = whole.clone();
    let separator = |c: char| c.is_whitespace() || SEPARATORS.contains(&c);
    loop {
        let s: Vec<char> = key.trim().chars().collect();
        // A date at the end starts after a non-digit, so `120261203` keeps its `1`.
        let at_end = |i: usize| {
            (i == 0 || !s[i].is_ascii_digit() || !s[i - 1].is_ascii_digit())
                && affix_len(&s[i..]) == Some(s.len() - i)
        };
        let rest: String = if let Some(n) = affix_len(&s) {
            let rest: String = s[n..].iter().collect();
            rest.trim_start_matches(separator).into()
        } else if let Some(i) = (0..s.len()).find(|&i| at_end(i)) {
            let rest: String = s[..i].iter().collect();
            rest.trim_end_matches(separator).into()
        } else {
            break;
        };
        key = rest;
    }
    let key = key.trim();
    let default = DEFAULT_TITLES.iter().any(|t| t.to_lowercase() == key);
    let recorder = RECORDER_NAMES.contains(&key);
    // A file counter left after a date (`20261203_001`) is no series either.
    let counter = key != whole && key.chars().all(|c| c.is_ascii_digit() || separator(c));
    (!key.is_empty() && !default && !recorder && !counter).then(|| key.to_string())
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

    /// The `idx` of the line that a decision or a to-do of `recording_id` comes from. `None` when
    /// no line fits or the recording is gone.
    pub fn source_line(&self, recording_id: &str, item: &str) -> Result<Option<u32>> {
        let Some(detail) = self.get_recording_detail(recording_id)? else {
            return Ok(None);
        };
        let segments = &detail.transcript.segments;
        let speakers = detail.speakers.iter();
        let names: Vec<&str> = speakers.filter_map(|s| s.display_name.as_deref()).collect();
        let item = without_meeting_labels(item, &detail.speakers);
        Ok(source_line(&item, segments, &names).map(|line| segments[line].idx))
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

    #[test]
    fn key_leaves_out_more_date_forms_and_their_separators() {
        for t in [
            "定例 12/3(水)",
            "定例 12/3（水）",
            "12月3日(水) 定例",
            "定例 12/3 (Wed)",
            "定例 (12/3(水))",
            "2026年12月3日 定例",
            "定例 2026.12.03",
            "[12/3] 定例",
            "【第3回】定例",
            "定例_2026-12-03",
            "定例 - 第3回",
            "定例・12/3",
            "定例: #4",
            "定例 | 12/3",
            "定例／2026/12/3",
            "20261203_定例",
            "定例 20261203",
            "定例（12/3）（水）",
            "(12/3)(水) 定例",
        ] {
            assert_eq!(series_key(t).as_deref(), Some("定例"), "{t}");
        }
        assert_eq!(series_key("定例_2026-12-03"), series_key("定例 2026-12-03"));
        let kept = [
            ("定例(水)", "定例(水)"),
            ("2026年 定例", "2026年 定例"),
            ("定例 1.2.3", "定例 1.2.3"),
            ("定例 20261303", "定例 20261303"),
            ("定例 20261232", "定例 20261232"),
            ("定例 120261203", "定例 120261203"),
            ("定例 12345", "定例 12345"),
            ("定例 12/3(祝)", "定例 12/3(祝)"),
            ("1on1#3", "1on1"),
            ("Q4第1回", "q4"),
            ("MTG2【第3回】", "mtg2"),
            ("1on1(12/3)", "1on1"),
            ("12345", "12345"),
        ];
        for (t, key) in kept {
            assert_eq!(series_key(t).as_deref(), Some(key), "{t}");
        }
        assert_ne!(series_key("定例(水)"), series_key("定例(金)"));
        for t in [
            "REC_20261203",
            "REC_20261210",
            "Audio 12/3",
            "Voice Memo 2026-12-03",
            "memo #2",
            "Zoom 20261203",
            "GMT20261203",
            "New Recording 3/4",
            "新規録音 12/3",
            "ボイスメモ_20261203",
            "音声 #3",
            "メモ 第1回",
            "20261203_001",
            "20261204_001",
        ] {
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
        let summary = finish_summary(&template_by_id("minutes", Lang::Ja), content.into(), &[]);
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

    #[test]
    fn source_line_is_a_line_of_that_recording() {
        let s = SqliteStore::open_in_memory().unwrap();
        for (id, said) in [("a", ["挨拶", "録画します"]), ("b", ["録画します", "挨拶"])]
        {
            rec(&s, id, None, 1);
            let segments = said.iter().enumerate().map(|(idx, text)| crate::Segment {
                idx: idx as u32,
                start_ms: idx as u64 * 1000,
                end_ms: idx as u64 * 1000 + 500,
                text: (*text).into(),
                speaker_id: None,
            });
            let transcript = Transcript {
                segments: segments.collect(),
                language: None,
            };
            s.replace_transcript(id, &transcript, &[]).unwrap();
        }
        assert_eq!(s.source_line("a", "録画する").unwrap(), Some(1));
        assert_eq!(s.source_line("b", "録画する").unwrap(), Some(0));
        assert_eq!(s.source_line("a", "予算").unwrap(), None);
        assert_eq!(s.source_line("nope", "録画する").unwrap(), None);
    }
}
