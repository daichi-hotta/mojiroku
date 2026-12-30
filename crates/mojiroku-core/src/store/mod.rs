//! SQLite history and detail storage (rusqlite, docs/engineering/spec.md §12).
//!
//! Keep core independent of Tauri. SqliteStore wraps a Mutex<Connection>, while src-tauri owns
//! app.manage and State. Keep relationships in SQL and these DTOs, leaving schemas.rs unchanged.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::schemas::LanguageSwitch;
use crate::schemas::{ActionItem, Recording, Segment, SourceType, Speaker, Summary, Transcript};

mod backup;
mod correction;
mod embedding;
mod job;
mod live_caption;
mod minutes_file;
mod note;
pub(crate) mod participant;
mod passage;
mod recording;
mod search;
mod segment_translation;
mod series;
mod speaker;
mod speaker_merge;
mod tag;
mod translation;
pub use backup::Backup;
pub use correction::SpeakerCorrection;
use embedding::{blob_to_f32, dot, f32_to_blob, l2_mean};
pub use job::{BACKGROUND_JOB_KINDS, TITLE_JOB_KIND, TRANSLATE_JOB_KIND};
pub use live_caption::{
    captions_by_track, place_in_recording, validate_live_captions, CaptionTrack,
    LiveCaptionArchive, SavedLiveCaption,
};
pub use minutes_file::MinutesFile;
pub use participant::{clean_participants, person_key};
pub use recording::{SegmentSpeakerChange, SegmentTextEdit};
pub use segment_translation::{SegmentTranslation, UntranslatedLine};
pub use series::{series_key, SeriesDecision, SeriesDigest, SeriesSession};
pub use translation::{validate_live_translations, SavedLiveTranslation};

/// History detail aggregates transcripts and summaries without adding recording_id to either.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordingDetail {
    pub recording: Recording,
    pub transcript: Transcript,
    pub summaries: Vec<Summary>,
    /// Default and renamed speakers, empty without diarization.
    #[serde(default)]
    pub speakers: Vec<Speaker>,
    /// Pending or running job, if any. Initialize the processing view without a second fetch
    /// (ADR-0024).
    #[serde(default)]
    pub active_job: Option<Job>,
}

/// Local speaker library entry. identified_count counts linked recordings (ADR-0018).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibrarySpeaker {
    pub id: String,
    pub name: String,
    pub identified_count: i64,
}

/// Library suggestion (ADR-0018). Return confidence and margin for user review.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeakerMatchSuggestion {
    pub speaker_id: String,
    /// Confirmed link, if any.
    pub linked_library_id: Option<String>,
    /// Nearest person, or None for an empty library.
    pub top_library_id: Option<String>,
    pub top_name: Option<String>,
    /// Nearest cosine similarity (0..1).
    pub confidence: Option<f64>,
    /// Lead over the runner-up. Larger means less ambiguity.
    pub margin: Option<f64>,
    /// Insufficient speech for enrollment.
    pub below_enroll_gate: bool,
}

/// Snapshot settings as JSON in jobs.params at enqueue time. Workers use the original language and
/// diarization settings even if preferences change while queued.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobParams {
    /// Include diarization (transcription jobs only).
    #[serde(default)]
    pub diarize: bool,
    /// Whisper language hint (None for automatic detection).
    #[serde(default)]
    pub stt_lang: Option<String>,
    /// Offline model captured at enqueue time. Old jobs default to turbo.
    #[serde(default)]
    pub transcription_model: String,
    /// What tells speakers apart, captured at enqueue time. Empty = Nemotron (ADR-0070).
    #[serde(default)]
    pub diarization_model: String,
    /// After speaker separation, name speakers who clearly match a person in the speaker
    /// library (Issue #227, ADR-0058). Captured from Settings at enqueue time; jobs queued by
    /// older versions do not name anyone.
    #[serde(default)]
    pub auto_name: bool,
    /// Settings' list of terms for Whisper, captured at enqueue time (Issue #327, ADR-0059).
    /// Jobs queued by older versions have none.
    #[serde(default)]
    pub terms: Vec<String>,
    /// Content language for speaker labels and default titles (ja or en).
    pub lang: String,
}

/// Persistent transcription or diarization job (ADR-0024). Deleting its recording cascades here.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub recording_id: String,
    /// "transcribe" | "diarize" | "title" ([`TITLE_JOB_KIND`]) | "translate" ([`TRANSLATE_JOB_KIND`]).
    pub kind: String,
    /// "pending" | "running" | "done" | "failed" | "canceled".
    pub status: String,
    pub params: JobParams,
    /// Last stage for display (decode, transcribe, diarization, merge).
    #[serde(default)]
    pub stage: Option<String>,
    /// Localized error key on failure.
    #[serde(default)]
    pub error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// History row with counts for status and type (Issue #109).
///
/// Leave Recording unchanged because MCP and persistence share it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordingRow {
    pub recording: Recording,
    /// Utterance count, zero before transcription.
    pub segment_count: u32,
    /// Speaker count including self in meetings, zero without diarization.
    pub speaker_count: u32,
    /// Saved minutes, summaries and action item lists.
    pub summary_count: u32,
    /// Most recently queued job, if any.
    pub latest_job: Option<JobBrief>,
    /// Tags of the user, in their order.
    pub tags: Vec<String>,
    /// The people of the speaker library who are linked to a speaker, by their IDs.
    pub people: Vec<String>,
}

/// A to-do that is not ticked yet, from the newest version of one template (Issue #342).
/// `recording_id`, `template_id`, `index` and `text` are what `set_action_item_done` takes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OpenActionItem {
    pub recording_id: String,
    pub recording_title: Option<String>,
    pub recording_created_at: String,
    /// The screen names an untitled recording by its kind and its start, which the length gives.
    pub recording_source_type: SourceType,
    pub recording_duration_ms: u64,
    pub template_id: String,
    pub index: usize,
    pub text: String,
    pub assignee: Option<String>,
    /// Whom `assignee` can mean: `self` for the user, `everyone` for a team, and the names that the user
    /// gave to speakers (`owners`).
    pub people: Vec<String>,
    /// Whether nobody but `people` can be meant.
    pub owner_is_clear: bool,
    pub due: Option<String>,
}

/// Job fields needed in the list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JobBrief {
    pub kind: String,
    pub status: String,
    pub error: Option<String>,
}

/// Full-text hit with its recording and context.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub recording: Recording,
    /// FTS5 snippet for trigrams, or the start of the matching text for LIKE.
    pub snippet: String,
    /// Only the note of the user has the words (Issue #644), so the recording opens there.
    #[serde(default)]
    pub in_note: bool,
}

/// One mutex-protected SQLite connection suffices for desktop concurrency.
pub struct SqliteStore {
    conn: Mutex<Connection>,
    /// How many passages were removed from each recording since the start.
    removals: Mutex<HashMap<String, u64>>,
}

const SCHEMA_VERSION: i64 = 21;

/// Minimum enrollment duration in ms (provisional, ADR-0018). Short clips gave unreliable
/// voiceprints even for the same person, so exclude them from matching and enrollment.
pub const MIN_ENROLL_MS: u64 = 20_000;

/// Provisional cosine threshold for automatic naming (ADR-0058). ADR-0018 measured 0.926 across
/// meetings for one person and at most 0.611 for different speakers on short clips.
pub const AUTO_NAME_MIN_COSINE: f64 = 0.75;
/// Minimum lead over the runner-up to avoid ambiguous automatic names (ADR-0058).
pub const AUTO_NAME_MIN_MARGIN: f64 = 0.15;

/// Speaker named by auto_name_speakers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoNamedSpeaker {
    pub speaker_id: String,
    pub library_id: String,
    pub name: String,
    pub confidence: f64,
}

const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS recordings (
  id          TEXT    PRIMARY KEY,
  source_type TEXT    NOT NULL,
  title       TEXT,
  duration_ms INTEGER NOT NULL,
  sample_rate INTEGER NOT NULL,
  language    TEXT,
  created_at  TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_recordings_created_at ON recordings(created_at DESC);

CREATE TABLE IF NOT EXISTS segments (
  id           INTEGER PRIMARY KEY,
  recording_id TEXT    NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  idx          INTEGER NOT NULL,
  start_ms     INTEGER NOT NULL,
  end_ms       INTEGER NOT NULL,
  text         TEXT    NOT NULL,
  speaker_id   TEXT
);
CREATE INDEX IF NOT EXISTS idx_segments_recording ON segments(recording_id, idx);

CREATE TABLE IF NOT EXISTS summaries (
  id           INTEGER PRIMARY KEY,
  recording_id TEXT    NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  template_id  TEXT    NOT NULL,
  content      TEXT    NOT NULL,
  created_at   TEXT    NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_summaries_recording ON summaries(recording_id);

CREATE TABLE IF NOT EXISTS action_items (
  id         INTEGER PRIMARY KEY,
  summary_id INTEGER NOT NULL REFERENCES summaries(id) ON DELETE CASCADE,
  idx        INTEGER NOT NULL,
  text       TEXT    NOT NULL,
  assignee   TEXT,
  due        TEXT
);
"#;

// v2 standalone FTS5 index. Store one title and newline-separated transcript per recording.
// Trigrams support substring searches of at least three characters in unspaced Japanese. Keep
// recording_id unindexed for lookup only.
const DDL_FTS: &str = r#"
CREATE VIRTUAL TABLE IF NOT EXISTS rec_fts USING fts5(
  title,
  body,
  recording_id UNINDEXED,
  tokenize = 'trigram'
);
"#;

// v3 speakers. Match segments.speaker_id (e.g. S1) and keep both the derivable default label and
// the user's display name. Older recordings return an empty list so the UI uses default labels.
const DDL_SPEAKERS: &str = r#"
CREATE TABLE IF NOT EXISTS speakers (
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  speaker_id   TEXT NOT NULL,
  label        TEXT NOT NULL,
  display_name TEXT,
  PRIMARY KEY (recording_id, speaker_id)
);
"#;

// v4 additive, idempotent speaker library (ADR-0018). speaker_embeddings stores L2-normalized
// centroids as little-endian f32 blobs plus speech duration for enrollment.
//   One row per speaker, cascading from recordings(id).
// speaker_library holds local people with app-generated UUIDs. speaker_matches links recording
// speakers to confirmed people. Older recordings have no rows and use UI defaults.
const DDL_SPEAKER_LIBRARY: &str = r#"
CREATE TABLE IF NOT EXISTS speaker_embeddings (
  recording_id TEXT    NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  speaker_id   TEXT    NOT NULL,
  vector       BLOB    NOT NULL,
  model        TEXT    NOT NULL,
  duration_ms  INTEGER NOT NULL,
  PRIMARY KEY (recording_id, speaker_id)
);
CREATE TABLE IF NOT EXISTS speaker_library (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE IF NOT EXISTS speaker_matches (
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  speaker_id   TEXT NOT NULL,
  library_id   TEXT NOT NULL REFERENCES speaker_library(id) ON DELETE CASCADE,
  confidence   REAL NOT NULL,
  created_at   TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (recording_id, speaker_id)
);
CREATE INDEX IF NOT EXISTS idx_speaker_matches_library ON speaker_matches(library_id);
"#;

// v10 rejected matches (Issue #227, ADR-0058).
// Keyed by recording and person, not by speaker id: a redo renumbers speakers, and the
// rejection must outlive it so auto-naming does not put the same name back.
const DDL_SPEAKER_REJECTIONS: &str = r#"
CREATE TABLE IF NOT EXISTS speaker_rejections (
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  library_id   TEXT NOT NULL REFERENCES speaker_library(id) ON DELETE CASCADE,
  created_at   TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (recording_id, library_id)
);
"#;

// v5 persistent queue (ADR-0024). Save recordings on stop or import, then queue transcription and
// diarization. A single worker avoids exhausting memory on 16 GB machines (ADR-0021). Recording
// deletion cascades to jobs.
const DDL_JOBS: &str = r#"
CREATE TABLE IF NOT EXISTS jobs (
  id           TEXT PRIMARY KEY,
  recording_id TEXT NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  kind         TEXT NOT NULL,
  status       TEXT NOT NULL,
  params       TEXT NOT NULL,
  stage        TEXT,
  error        TEXT,
  created_at   TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at   TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_jobs_status ON jobs(status);
CREATE INDEX IF NOT EXISTS idx_jobs_recording ON jobs(recording_id);
"#;

impl SqliteStore {
    /// Open a database file, apply pragmas and migrate.
    pub fn open(db_path: &Path) -> Result<Self> {
        Self::init(Connection::open(db_path)?)
    }

    /// In-memory database for tests.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Open for external readers such as MCP.
    ///
    /// Only check user_version. Never migrate or set journal_mode here since the app and reader may
    /// be updated independently and the app owns the schema.
    ///
    /// Use an OS read-write handle because SQLITE_OPEN_READ_ONLY cannot create WAL side files when
    /// the app is closed. Issue no writes.
    ///
    /// Reject schemas newer than SCHEMA_VERSION to avoid misreading data. Allow older schemas where
    /// possible.
    pub fn open_readonly(db_path: &Path) -> Result<Self> {
        let conn = Connection::open(db_path)?;
        // Enforce read-only SQL with query_only while still allowing WAL side files.
        conn.pragma_update(None, "query_only", "ON")?;
        ensure_supported_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            removals: Default::default(),
        })
    }

    /// Long-lived readers such as mojiroku-mcp --http must recheck for app upgrades after opening.
    /// Use the same error as open_readonly.
    pub fn ensure_supported_schema(&self) -> Result<()> {
        ensure_supported_schema(&self.conn())
    }

    fn init(conn: Connection) -> Result<Self> {
        // Enable foreign keys on every connection for cascading deletes.
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Deleted words are overwritten, not only marked as free.
        conn.pragma_update(None, "secure_delete", "ON")?;
        migrate(&conn)?;
        // Removed words can still be in the file when the app ended too early or the disk was full, and in the
        // log when another program read the database then (ADR-0095).
        passage::tidy_up_if_owed(&conn);
        let _ = empty_log(&conn);
        Ok(Self {
            conn: Mutex::new(conn),
            removals: Default::default(),
        })
    }

    /// Centralize locking. As with unwrap, panic on poisoning but include context. Use a mutable
    /// guard for writes.
    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().expect("db mutex poisoned")
    }
}

/// Move the log of SQLite into the database file and cut it to nothing. False while another program reads.
fn empty_log(conn: &Connection) -> Result<bool> {
    let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    Ok(busy == 0)
}

/// Allow user_version up to SCHEMA_VERSION, including older readable schemas.
fn ensure_supported_schema(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(CoreError::Db(format!(
            "DB schema version {version} is newer than supported {SCHEMA_VERSION}; \
             update mojiroku-mcp to match the app"
        )));
    }
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;

    // v1 idempotent base tables for new and existing databases.
    if version < 1 {
        conn.execute_batch(DDL)?;
    }

    // v2 create and backfill FTS atomically. Use unchecked_transaction because migrate has only a
    // shared reference.
    if version < 2 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(DDL_FTS)?;
        backfill_fts(&tx)?;
        tx.commit()?;
    }

    // v3 add speakers. Older recordings lack diarization and need no backfill.
    if version < 3 {
        conn.execute_batch(DDL_SPEAKERS)?;
    }

    // v4 add the speaker library without backfill (ADR-0018).
    if version < 4 {
        conn.execute_batch(DDL_SPEAKER_LIBRARY)?;
    }

    // v5 add jobs and summaries.stale atomically. ALTER TABLE ADD COLUMN lacks IF NOT EXISTS, so
    // check table_info before retrying a failed migration to avoid duplicate columns.
    if version < 5 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(DDL_JOBS)?;
        if !column_exists(&tx, "summaries", "stale")? {
            tx.execute_batch("ALTER TABLE summaries ADD COLUMN stale INTEGER NOT NULL DEFAULT 0")?;
        }
        tx.commit()?;
    }

    // v6: recordings.mic_offset_ms (Issue #65): start offset between the mic and system
    // tracks of a meeting recording, in ms (positive = mic started later). NULL for older
    // rows and single-track recordings. ADD COLUMN is not idempotent, so check first (as v5).
    if version < 6 && !column_exists(conn, "recordings", "mic_offset_ms")? {
        conn.execute_batch("ALTER TABLE recordings ADD COLUMN mic_offset_ms INTEGER")?;
    }

    // v7: saved live-caption translations, separate from the final transcript.
    if version < 7 {
        conn.execute_batch(translation::DDL)?;
    }

    // v8: the saved live (realtime) transcript, separate from the final transcript (ADR-0048).
    if version < 8 {
        conn.execute_batch(live_caption::DDL)?;
    }

    // v9 speakers.manual (Issue #260) marks speakers created by splitting a turn
    // (`set_segment_new_speaker`). Only those are deleted once they have no lines left; diarized
    // speakers without a voiceprint stay. ADD COLUMN is not idempotent, so check first (as v5).
    if version < 9 && !column_exists(conn, "speakers", "manual")? {
        conn.execute_batch("ALTER TABLE speakers ADD COLUMN manual INTEGER NOT NULL DEFAULT 0")?;
    }

    // v10: speaker_rejections (additive, IF NOT EXISTS).
    if version < 10 {
        conn.execute_batch(DDL_SPEAKER_REJECTIONS)?;
    }

    // v11: speaker_corrections (Issue #332, additive). Older corrections were not recorded.
    if version < 11 {
        conn.execute_batch(correction::DDL)?;
    }

    // v12: action_items.done_at (Issue #337): when the user ticked the to-do, NULL = not done.
    // ADD COLUMN is not idempotent, so check first (as v5).
    if version < 12 && !column_exists(conn, "action_items", "done_at")? {
        conn.execute_batch("ALTER TABLE action_items ADD COLUMN done_at TEXT")?;
    }

    // v13: recordings.language_switches (Issue #355): JSON list of LanguageSwitch, NULL when
    // nobody switched. ADD COLUMN is not idempotent, so check first (as v6).
    if version < 13 && !column_exists(conn, "recordings", "language_switches")? {
        conn.execute_batch("ALTER TABLE recordings ADD COLUMN language_switches TEXT")?;
    }

    // v14: segment_translations (ADR-0062, additive). Older recordings have no translations.
    if version < 14 {
        conn.execute_batch(segment_translation::DDL)?;
    }

    // v15: recording_participants (Issue #489, additive). Older recordings have no list.
    if version < 15 {
        conn.execute_batch(participant::DDL)?;
    }

    // v16: the track and the times of live captions (Issue #472), NULL for older captions. In one
    // transaction, because ADD COLUMN is not idempotent (as v5).
    if version < 16 && !column_exists(conn, "live_captions", "track")? {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(live_caption::ADD_TRACK_AND_TIMES)?;
        tx.commit()?;
    }

    // v17: no new columns. Minutes from before the app wrote names and left out 「不明」 get both once.
    if version < 17 {
        let tx = conn.unchecked_transaction()?;
        speaker::update_old_minutes(&tx)?;
        // In the same transaction, because a second run could change a name given in between.
        tx.pragma_update(None, "user_version", 17)?;
        tx.commit()?;
    }

    // v18: recording_notes (Issue #644, additive). Older recordings have no note.
    if version < 18 {
        conn.execute_batch(note::DDL)?;
    }

    // v19: minutes_files (ADR-0092, additive). Nothing was saved in a folder before.
    if version < 19 {
        conn.execute_batch(minutes_file::DDL)?;
    }

    // v20: recording_tags (additive), and minutes_files_owed anew. Older recordings have no tags.
    if version < 20 {
        conn.execute_batch(minutes_file::OWED_DDL)?;
        conn.execute_batch(tag::DDL)?;
    }

    // v21: which minutes were made before a passage was removed, and whether the file has to be tidied up
    // (ADR-0095).
    if version < 21 {
        if !column_exists(conn, "summaries", "before_removal")? {
            conn.execute_batch(
                "ALTER TABLE summaries ADD COLUMN before_removal INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        conn.execute_batch(passage::DDL)?;
    }

    // Bump once at the end. On retries from before v2, backfill_fts clears the table first.
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// Guard non-idempotent ALTER TABLE ADD COLUMN.
fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    // Column 1 of table_info is the name.
    let exists = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .iter()
        .any(|name| name == column);
    Ok(exists)
}

/// Guard reads of tables such as jobs that pre-v5 databases opened by MCP may lack.
fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![table],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// Rebuild rec_fts from scratch for safe retries. As in save_recording, join segment text in idx
/// order with newlines.
fn backfill_fts(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM rec_fts", [])?;
    let recs: Vec<(String, String)> = {
        let mut stmt = conn.prepare("SELECT id, COALESCE(title, '') FROM recordings")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    let mut seg_stmt =
        conn.prepare("SELECT text FROM segments WHERE recording_id = ?1 ORDER BY idx ASC")?;
    let mut ins =
        conn.prepare("INSERT INTO rec_fts (title, body, recording_id) VALUES (?1, ?2, ?3)")?;
    for (id, title) in recs {
        let body: Vec<String> = seg_stmt
            .query_map(params![id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ins.execute(params![title, body.join("\n"), id])?;
    }
    Ok(())
}

fn row_to_recording(r: &rusqlite::Row) -> rusqlite::Result<Recording> {
    Ok(Recording {
        id: r.get(0)?,
        source_type: source_type_from_str(&r.get::<_, String>(1)?),
        title: r.get(2)?,
        duration_ms: r.get::<_, i64>(3)? as u64,
        sample_rate: r.get::<_, i64>(4)? as u32,
        created_at: r.get(5)?,
    })
}

/// Match serde's snake_case names.
fn source_type_str(s: SourceType) -> &'static str {
    match s {
        SourceType::File => "file",
        SourceType::Mic => "mic",
        SourceType::Live => "live",
        SourceType::System => "system",
    }
}

fn source_type_from_str(s: &str) -> SourceType {
    match s {
        "mic" => SourceType::Mic,
        "live" => SourceType::Live,
        "system" => SourceType::System,
        _ => SourceType::File,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn rec(id: &str) -> Recording {
        Recording {
            id: id.to_string(),
            source_type: SourceType::File,
            title: Some("テスト録音".into()),
            duration_ms: 1234,
            sample_rate: 16000,
            created_at: "2026-06-24T10:00:00Z".into(),
        }
    }

    pub(super) fn transcript() -> Transcript {
        Transcript {
            language: Some("ja".into()),
            segments: vec![
                Segment {
                    idx: 0,
                    start_ms: 0,
                    end_ms: 1000,
                    text: "あ".into(),
                    speaker_id: None,
                },
                Segment {
                    idx: 0,
                    start_ms: 1000,
                    end_ms: 2000,
                    text: "い".into(),
                    speaker_id: None,
                },
                Segment {
                    idx: 0,
                    start_ms: 2000,
                    end_ms: 3000,
                    text: "う".into(),
                    speaker_id: None,
                },
            ],
        }
    }

    fn summary(template: &str, items: Vec<ActionItem>) -> Summary {
        Summary {
            template_id: template.into(),
            content: format!("{template} の本文"),
            action_items: items,
            stale: false,
        }
    }

    fn emb(id: &str, v: Vec<f32>, dur_ms: u64) -> crate::diarization::SpeakerEmbedding {
        crate::diarization::SpeakerEmbedding {
            speaker_id: id.into(),
            vector: v,
            duration_ms: dur_ms,
        }
    }

    #[test]
    fn speaker_library_identify_cross_recording() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript(), &[]).unwrap();
        s.save_recording(&rec("B"), &transcript(), &[]).unwrap();
        // A has two orthogonal 60s speakers. B repeats S1 for 60s but S2 has only 10s.
        s.save_speaker_embeddings(
            "A",
            &[
                emb("S1", vec![1.0, 0.0], 60_000),
                emb("S2", vec![0.0, 1.0], 60_000),
            ],
            "titanet",
        )
        .unwrap();
        s.save_speaker_embeddings(
            "B",
            &[
                emb("S1", vec![1.0, 0.0], 60_000),
                emb("S2", vec![0.0, 1.0], 10_000),
            ],
            "titanet",
        )
        .unwrap();
        // Library P1=A/S1, P2=A/S2.
        s.add_library_speaker("P1", "Daichi").unwrap();
        s.add_library_speaker("P2", "Other").unwrap();
        s.link_speaker("A", "S1", "P1", 1.0).unwrap();
        s.link_speaker("A", "S2", "P2", 1.0).unwrap();

        // B/S1 matches P1. B/S2 fails the duration gate.
        let sug = s.identify_speakers("B").unwrap();
        let s1 = sug.iter().find(|x| x.speaker_id == "S1").unwrap();
        assert_eq!(s1.top_library_id.as_deref(), Some("P1"));
        assert!(s1.confidence.unwrap() > 0.99);
        assert!(s1.margin.unwrap() > 0.9);
        assert!(!s1.below_enroll_gate);
        let s2 = sug.iter().find(|x| x.speaker_id == "S2").unwrap();
        assert!(s2.below_enroll_gate);
        assert!(s2.top_library_id.is_none());

        // List and link counts.
        let lib = s.list_library_speakers().unwrap();
        assert_eq!(lib.len(), 2);
        assert!(lib.iter().all(|l| l.identified_count == 1));

        // Leave A out when matching A. Return confirmed links even without candidates.
        let sa = s.identify_speakers("A").unwrap();
        assert!(sa.iter().all(|x| x.top_library_id.is_none()));
        assert_eq!(
            sa.iter()
                .find(|x| x.speaker_id == "S1")
                .unwrap()
                .linked_library_id
                .as_deref(),
            Some("P1")
        );
    }

    #[test]
    fn auto_name_names_clear_matches_only() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_recording(&rec("B"), &transcript_with_speakers(), &speakers())
            .unwrap();
        // A: S1=[1,0] (P1), S2=[0,1] (P2). B: S1 is P1's voice; S2 sits between the two people.
        s.save_speaker_embeddings(
            "A",
            &[
                emb("S1", vec![1.0, 0.0], 60_000),
                emb("S2", vec![0.0, 1.0], 60_000),
            ],
            "titanet",
        )
        .unwrap();
        s.save_speaker_embeddings(
            "B",
            &[
                emb("S1", vec![1.0, 0.05], 60_000),
                emb("S2", vec![0.7, 0.7], 60_000),
            ],
            "titanet",
        )
        .unwrap();
        s.add_library_speaker("P1", "Daichi").unwrap();
        s.add_library_speaker("P2", "Other").unwrap();
        s.link_speaker("A", "S1", "P1", 1.0).unwrap();
        s.link_speaker("A", "S2", "P2", 1.0).unwrap();

        let named = s.auto_name_speakers("B").unwrap();
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].speaker_id, "S1");
        assert_eq!(named[0].library_id, "P1");
        let d = s.get_recording_detail("B").unwrap().unwrap();
        let name = |id: &str| {
            d.speakers
                .iter()
                .find(|x| x.id == id)
                .unwrap()
                .display_name
                .clone()
        };
        assert_eq!(name("S1").as_deref(), Some("Daichi"));
        assert_eq!(name("S2"), None);
        let sug = s.identify_speakers("B").unwrap();
        let s1 = sug.iter().find(|x| x.speaker_id == "S1").unwrap();
        assert_eq!(s1.linked_library_id.as_deref(), Some("P1"));

        // Running again changes nothing: S1 is linked now.
        assert!(s.auto_name_speakers("B").unwrap().is_empty());
    }

    #[test]
    fn auto_name_keeps_names_the_user_gave() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_recording(&rec("B"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_speaker_embeddings("A", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.save_speaker_embeddings("B", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.add_library_speaker("P1", "Daichi").unwrap();
        s.link_speaker("A", "S1", "P1", 1.0).unwrap();
        s.rename_speaker("B", "S1", Some("Guest")).unwrap();

        assert!(s.auto_name_speakers("B").unwrap().is_empty());
        let d = s.get_recording_detail("B").unwrap().unwrap();
        assert_eq!(d.speakers[0].display_name.as_deref(), Some("Guest"));
    }

    #[test]
    fn auto_name_relinks_a_name_carried_over_by_a_redo() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_recording(&rec("B"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_speaker_embeddings("A", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.save_speaker_embeddings("B", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.add_library_speaker("P1", "Daichi").unwrap();
        s.link_speaker("A", "S1", "P1", 1.0).unwrap();
        // What a redo leaves behind: the carried name, but no library link.
        s.rename_speaker("B", "S1", Some("Daichi")).unwrap();

        let named = s.auto_name_speakers("B").unwrap();
        assert_eq!(named.len(), 1);
        let sug = s.identify_speakers("B").unwrap();
        assert_eq!(sug[0].linked_library_id.as_deref(), Some("P1"));
        let d = s.get_recording_detail("B").unwrap().unwrap();
        assert_eq!(d.speakers[0].display_name.as_deref(), Some("Daichi"));
    }

    #[test]
    fn auto_name_does_not_bring_back_a_rejected_person() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_recording(&rec("B"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_speaker_embeddings("A", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.save_speaker_embeddings("B", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.add_library_speaker("P1", "Daichi").unwrap();
        s.link_speaker("A", "S1", "P1", 1.0).unwrap();
        assert_eq!(s.auto_name_speakers("B").unwrap().len(), 1);

        // Rejecting a match clears the link and name and prevents automatic renaming on retry.
        s.reject_speaker_match("B", "S1").unwrap();
        let d = s.get_recording_detail("B").unwrap().unwrap();
        assert_eq!(d.speakers[0].display_name, None);
        assert_eq!(s.identify_speakers("B").unwrap()[0].linked_library_id, None);
        assert!(s.auto_name_speakers("B").unwrap().is_empty());
        // Other recordings are not affected.
        s.save_recording(&rec("C"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_speaker_embeddings("C", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        assert_eq!(s.auto_name_speakers("C").unwrap().len(), 1);
    }

    #[test]
    fn replace_transcript_drops_links_and_voiceprints_of_renumbered_speakers() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.add_library_speaker("P1", "Daichi").unwrap();
        s.link_speaker("A", "S1", "P1", 1.0).unwrap();
        s.save_speaker_embeddings("A", &[emb("S1", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.replace_transcript("A", &transcript_with_speakers(), &speakers())
            .unwrap();
        let count = |table: &str| -> i64 {
            s.conn()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count("speaker_matches"), 0);
        assert_eq!(count("speaker_embeddings"), 0);
    }

    #[test]
    fn speaker_library_counts_recordings_not_speakers() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript(), &[]).unwrap();
        s.save_recording(&rec("B"), &transcript(), &[]).unwrap();
        s.add_library_speaker("P1", "X").unwrap();
        // A split one person into two speakers with the same name. Include another recording B.
        s.link_speaker("A", "S1", "P1", 1.0).unwrap();
        s.link_speaker("A", "S2", "P1", 1.0).unwrap();
        s.link_speaker("B", "S1", "P1", 1.0).unwrap();
        let lib = s.list_library_speakers().unwrap();
        assert_eq!(lib[0].identified_count, 2);
    }

    #[test]
    fn speaker_library_cascade_on_recording_delete() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("A"), &transcript(), &[]).unwrap();
        s.save_speaker_embeddings("A", &[emb("S1", vec![0.6, 0.8], 30_000)], "titanet")
            .unwrap();
        s.add_library_speaker("P1", "X").unwrap();
        s.link_speaker("A", "S1", "P1", 0.9).unwrap();
        // Deletion cascades to speaker_embeddings and speaker_matches.
        s.delete_recording("A").unwrap();
        let lib = s.list_library_speakers().unwrap();
        assert_eq!(lib.len(), 1);
        assert_eq!(lib[0].identified_count, 0);
    }

    #[test]
    fn save_and_list() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        let list = s.list_recordings().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "r1");
        assert_eq!(list[0].duration_ms, 1234);
        assert_eq!(list[0].title.as_deref(), Some("テスト録音"));
    }

    #[test]
    fn system_source_type_is_saved_as_system_and_read_back() {
        let s = SqliteStore::open_in_memory().unwrap();
        let mut r = rec("r1");
        r.source_type = SourceType::System;
        s.save_recording(&r, &transcript(), &[]).unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.recording.source_type, SourceType::System);
        assert_eq!(source_type_str(SourceType::System), "system");
    }

    #[test]
    fn detail_preserves_segment_order() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.recording.id, "r1");
        assert_eq!(d.transcript.language.as_deref(), Some("ja"));
        let texts: Vec<&str> = d
            .transcript
            .segments
            .iter()
            .map(|x| x.text.as_str())
            .collect();
        assert_eq!(texts, vec!["あ", "い", "う"]); // Ascending idx
    }

    #[test]
    fn multiple_summaries_with_action_items() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        s.save_summary(
            "r1",
            &summary(
                "minutes",
                vec![ActionItem {
                    text: "Xをやる".into(),
                    assignee: Some("alice".into()),
                    due: None,
                    done: false,
                }],
            ),
        )
        .unwrap();
        s.save_summary("r1", &summary("summary", vec![])).unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.summaries.len(), 2);
        assert_eq!(d.summaries[0].template_id, "minutes");
        assert_eq!(d.summaries[0].action_items.len(), 1);
        assert_eq!(d.summaries[0].action_items[0].text, "Xをやる");
        assert_eq!(
            d.summaries[0].action_items[0].assignee.as_deref(),
            Some("alice")
        );
        assert_eq!(d.summaries[1].template_id, "summary");
    }

    #[test]
    fn regenerated_summary_collapses_to_latest_per_template() {
        // Keep regenerated rows in storage but show only the latest per template in first-seen
        // order, so exports omit older versions.
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap(); // Original
        s.save_summary("r1", &summary("summary", vec![])).unwrap();
        s.save_summary(
            "r1",
            &Summary {
                template_id: "minutes".into(),
                content: "改訂版の議事録".into(), // Regenerated
                action_items: vec![],
                stale: false,
            },
        )
        .unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        // Keep minutes first with updated content, followed by summary.
        assert_eq!(d.summaries.len(), 2);
        assert_eq!(d.summaries[0].template_id, "minutes");
        assert_eq!(d.summaries[0].content, "改訂版の議事録");
        assert_eq!(d.summaries[1].template_id, "summary");
    }

    #[test]
    fn restore_previous_summary_undoes_the_latest_redo() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        let first = summary(
            "minutes",
            vec![ActionItem {
                text: "初版の宿題".into(),
                assignee: Some("田中".into()),
                due: None,
                done: false,
            }],
        );
        s.save_summary("r1", &first).unwrap();
        s.save_summary("r1", &summary("summary", vec![])).unwrap();
        let redo = Summary {
            template_id: "minutes".into(),
            content: "作り直した議事録".into(),
            action_items: vec![ActionItem {
                text: "新しい宿題".into(),
                assignee: None,
                due: None,
                done: false,
            }],
            stale: false,
        };
        let redo_id = s.save_summary("r1", &redo).unwrap();

        let restored = s
            .restore_previous_summary("r1", "minutes", redo_id)
            .unwrap();
        assert_eq!(restored, Some(first.clone()));
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.summaries.len(), 2);
        assert_eq!(d.summaries[0], first);
        // The redo's to-do went with it; the other template is untouched.
        let conn = s.conn();
        let items: i64 = conn
            .query_row("SELECT COUNT(*) FROM action_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(items, 1);
        drop(conn);
        assert_eq!(d.summaries[1].template_id, "summary");
    }

    fn todo(text: &str) -> ActionItem {
        ActionItem {
            text: text.into(),
            assignee: None,
            due: None,
            done: false,
        }
    }

    fn done_flags(s: &SqliteStore) -> Vec<bool> {
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        d.summaries[0].action_items.iter().map(|a| a.done).collect()
    }

    fn done_ats(s: &SqliteStore) -> Vec<Option<String>> {
        let conn = s.conn();
        let mut stmt = conn
            .prepare("SELECT done_at FROM action_items ORDER BY summary_id, idx")
            .unwrap();
        let rows = stmt.query_map([], |r| r.get(0)).unwrap();
        rows.map(|r| r.unwrap()).collect()
    }

    #[test]
    fn action_item_done_is_set_and_cleared_only_for_the_same_text() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        s.save_summary("r1", &summary("minutes", vec![todo("A"), todo("B")]))
            .unwrap();
        s.set_action_item_done("r1", "minutes", 1, "B", true)
            .unwrap();
        assert_eq!(done_flags(&s), vec![false, true]);
        let changed =
            |r: Result<()>| matches!(r, Err(CoreError::Db(m)) if m == "error.action_item.changed");
        assert!(changed(
            s.set_action_item_done("r1", "minutes", 0, "B", true)
        ));
        assert!(changed(
            s.set_action_item_done("r1", "minutes", 2, "B", false)
        ));
        assert!(changed(
            s.set_action_item_done("r1", "summary", 0, "A", true)
        ));
        assert_eq!(done_flags(&s), vec![false, true]);
        s.set_action_item_done("r1", "minutes", 1, "B", false)
            .unwrap();
        assert_eq!(done_flags(&s), vec![false, false]);
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(
            !d.summaries[0].stale,
            "ticking does not mark the summary out of date"
        );
    }

    #[test]
    fn finished_action_items_carry_over_to_a_redo_and_undo_restores_the_old_state() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        s.save_summary("r1", &summary("minutes", vec![todo("A"), todo("B")]))
            .unwrap();
        s.set_action_item_done("r1", "minutes", 0, "A", true)
            .unwrap();
        let redo = summary("minutes", vec![todo("C"), todo("A"), todo("B")]);
        let redo_id = s.save_summary("r1", &redo).unwrap();
        assert_eq!(done_flags(&s), vec![false, true, false]);
        let ats = done_ats(&s);
        assert!(ats[0].is_some());
        assert_eq!(ats[3], ats[0], "the same done_at as the version before");

        s.set_action_item_done("r1", "minutes", 2, "B", true)
            .unwrap();
        let restored = s
            .restore_previous_summary("r1", "minutes", redo_id)
            .unwrap()
            .unwrap();
        assert_eq!(
            restored
                .action_items
                .iter()
                .map(|a| a.done)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
        assert_eq!(done_flags(&s), vec![true, false]);
        let twice = summary("minutes", vec![todo("A"), todo("A")]);
        s.save_summary("r1", &twice).unwrap();
        assert_eq!(done_flags(&s), vec![true, false], "one finished copy only");

        s.delete_recording("r1").unwrap();
        assert!(done_ats(&s).is_empty());
    }

    #[test]
    fn a_finished_to_do_stays_finished_when_its_speaker_gets_the_label_from_the_screen() {
        let s = SqliteStore::open_in_memory().unwrap();
        let speaker = Speaker {
            id: "S2".into(),
            label: "相手2".into(),
            display_name: None,
        };
        s.save_recording(&rec("r1"), &transcript(), &[speaker])
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![todo("話者2に送る")]))
            .unwrap();
        s.set_action_item_done("r1", "minutes", 0, "話者2に送る", true)
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![todo("相手2に送る")]))
            .unwrap();
        assert_eq!(done_flags(&s), vec![true]);
    }

    #[test]
    fn migration_from_v11_adds_done_at_and_keeps_action_items() {
        let path = std::env::temp_dir().join(format!(
            "mojiroku-action-done-{}.db",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        {
            let s = SqliteStore::open(&path).unwrap();
            s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
            s.save_summary("r1", &summary("minutes", vec![todo("A")]))
                .unwrap();
            s.conn()
                .execute_batch(
                    "ALTER TABLE action_items DROP COLUMN done_at; PRAGMA user_version=11;",
                )
                .unwrap();
            assert_eq!(done_flags(&s), vec![false], "an old DB reads as not done");
        }
        {
            let s = SqliteStore::open(&path).unwrap();
            assert!(column_exists(&s.conn(), "action_items", "done_at").unwrap());
            assert_eq!(done_flags(&s), vec![false]);
            s.set_action_item_done("r1", "minutes", 0, "A", true)
                .unwrap();
            assert_eq!(done_flags(&s), vec![true]);
        }
        let _ = std::fs::remove_file(path);
    }

    fn open_texts(s: &SqliteStore) -> Vec<(String, String)> {
        let items = s.list_open_action_items().unwrap();
        items
            .into_iter()
            .map(|a| (a.recording_id, a.text))
            .collect()
    }

    fn pair(id: &str, text: &str) -> (String, String) {
        (id.to_string(), text.to_string())
    }

    #[test]
    fn a_question_reads_the_newest_minutes_or_else_the_summary() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        assert_eq!(s.minutes_text("r1").unwrap(), None);
        let save = |template: &str, content: &str| {
            let content = content.to_string();
            let summary = Summary {
                content,
                ..summary(template, vec![])
            };
            s.save_summary("r1", &summary).unwrap();
            s.minutes_text("r1").unwrap().unwrap().0
        };
        assert_eq!(save("own", "own text"), "own text");
        assert_eq!(save("summary", "short"), "short");
        assert_eq!(save("minutes", "old"), "old");
        assert_eq!(save("minutes", "new"), "new");
        assert_eq!(save("summary", "shorter"), "new");
        let stale = || s.minutes_text("r1").unwrap().unwrap().1;
        assert!(!stale());
        s.conn()
            .execute("UPDATE summaries SET stale = 1", [])
            .unwrap();
        assert!(stale());
        assert_eq!(s.minutes_text("gone").unwrap(), None);
    }

    #[test]
    fn open_action_items_come_from_the_newest_version_of_every_recording() {
        let s = SqliteStore::open_in_memory().unwrap();
        let newer = Recording {
            created_at: "2026-06-25T10:00:00Z".into(),
            ..rec("r2")
        };
        for r in [rec("r1"), newer, rec("r3"), rec("r4")] {
            s.save_recording(&r, &transcript(), &[]).unwrap();
        }
        s.save_summary("r1", &summary("minutes", vec![todo("old")]))
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![todo("A"), todo("B")]))
            .unwrap();
        s.save_summary("r2", &summary("minutes", vec![todo("C")]))
            .unwrap();
        s.save_summary("r3", &summary("minutes", vec![])).unwrap();
        s.save_summary("r4", &summary("minutes", vec![todo("D")]))
            .unwrap();
        s.delete_recording("r4").unwrap();
        assert_eq!(
            open_texts(&s),
            vec![pair("r2", "C"), pair("r1", "A"), pair("r1", "B")]
        );

        let b = s.list_open_action_items().unwrap().remove(2);
        assert_eq!((b.template_id.as_str(), b.index), ("minutes", 1));
        assert_eq!(b.recording_title.as_deref(), Some("テスト録音"));
        assert_eq!(b.recording_source_type, SourceType::File);
        assert!(b.recording_duration_ms > 0);
        s.set_action_item_done(&b.recording_id, &b.template_id, b.index, &b.text, true)
            .unwrap();
        assert_eq!(open_texts(&s), vec![pair("r2", "C"), pair("r1", "A")]);

        s.conn()
            .execute_batch("ALTER TABLE action_items DROP COLUMN done_at")
            .unwrap();
        assert_eq!(
            open_texts(&s),
            vec![pair("r2", "C"), pair("r1", "A"), pair("r1", "B")],
            "a DB without done_at reads every to-do as open"
        );
    }

    #[test]
    fn the_owner_with_the_name_of_the_user_is_the_user() {
        let s = SqliteStore::open_in_memory().unwrap();
        let me = Speaker {
            id: crate::merge::SELF_SPEAKER_ID.into(),
            label: "自分".into(),
            display_name: Some("佐藤".into()),
        };
        s.save_recording(&rec("r1"), &transcript(), &[me]).unwrap();
        s.save_recording(&rec("r2"), &transcript(), &[]).unwrap();
        for id in ["r1", "r2"] {
            let owned = ActionItem {
                assignee: Some("佐藤、田中".into()),
                ..todo("A")
            };
            s.save_summary(id, &summary("minutes", vec![owned]))
                .unwrap();
        }
        // Also where the user has not given the name again. Nobody has the name 「田中」.
        for item in s.list_open_action_items().unwrap() {
            assert_eq!(item.people, ["self"], "{}", item.recording_id);
            assert!(!item.owner_is_clear);
        }
    }

    #[test]
    fn an_owner_is_not_clear_after_two_speakers_changed_names() {
        let s = SqliteStore::open_in_memory().unwrap();
        let speaker = |id: &str, name: &str| Speaker {
            id: id.into(),
            label: id.into(),
            display_name: (!name.is_empty()).then(|| name.into()),
        };
        let speakers = [speaker("S1", "Sam"), speaker("S2", "")];
        s.save_recording(&rec("r1"), &transcript(), &speakers)
            .unwrap();
        let owned = ActionItem {
            assignee: Some("Sam".into()),
            ..todo("A")
        };
        s.save_summary("r1", &summary("minutes", vec![owned]))
            .unwrap();
        let is_clear = || s.list_open_action_items().unwrap()[0].owner_is_clear;
        assert!(is_clear());
        s.rename_speaker("r1", "S1", Some("Kim")).unwrap();
        s.rename_speaker("r1", "S2", Some("Sam")).unwrap();
        assert!(!is_clear());
        // The MCP server also reads a DB from before v5, which has no such mark.
        s.conn()
            .execute("ALTER TABLE summaries DROP COLUMN stale", [])
            .unwrap();
        assert!(is_clear());
    }

    #[test]
    fn open_action_items_keep_the_template_order_of_the_detail_view() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        for (template, text) in [
            ("custom-1", "old"),
            ("custom-2", "D"),
            ("action_items", "B"),
            ("custom-1", "C"),
            ("minutes", "A"),
        ] {
            s.save_summary("r1", &summary(template, vec![todo(text)]))
                .unwrap();
        }
        // The built-in templates first, then the others by their oldest version.
        let texts: Vec<_> = open_texts(&s).into_iter().map(|(_, text)| text).collect();
        assert_eq!(texts, ["A", "B", "C", "D"]);
    }

    #[test]
    fn restore_previous_summary_keeps_the_only_version() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        let id = s.save_summary("r1", &summary("minutes", vec![])).unwrap();
        assert_eq!(
            s.restore_previous_summary("r1", "minutes", id).unwrap(),
            None
        );
        assert_eq!(
            s.restore_previous_summary("r1", "summary", id).unwrap(),
            None
        );
        assert_eq!(
            s.restore_previous_summary("nope", "minutes", id).unwrap(),
            None
        );
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.summaries, vec![summary("minutes", vec![])]);
    }

    #[test]
    fn restore_previous_summary_only_undoes_the_redo_it_names() {
        // Two quick redos (Issue #287): the first notice's undo must not delete the second.
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        let version = |content: &str| Summary {
            template_id: "minutes".into(),
            content: content.into(),
            action_items: vec![],
            stale: false,
        };
        s.save_summary("r1", &version("v1")).unwrap();
        let second = s.save_summary("r1", &version("v2")).unwrap();
        let third = s.save_summary("r1", &version("v3")).unwrap();
        let count = || -> i64 {
            s.conn()
                .query_row("SELECT COUNT(*) FROM summaries", [], |r| r.get(0))
                .unwrap()
        };

        assert_eq!(
            s.restore_previous_summary("r1", "minutes", second).unwrap(),
            None
        );
        assert_eq!(count(), 3);
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.summaries, vec![version("v3")]);

        let restored = s.restore_previous_summary("r1", "minutes", third).unwrap();
        assert_eq!(restored, Some(version("v2")));
        assert_eq!(count(), 2);
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.summaries, vec![version("v2")]);
    }

    const EDITED_FROM: &str = "# 決まったこと\n- 出す\n\n# やること\n- 送る（担当: 佐藤）\n- 書く";

    /// A recording with minutes of this text and these to-dos, the first one ticked.
    fn store_with_minutes(content: &str, items: Vec<ActionItem>) -> SqliteStore {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        let first = items[0].text.clone();
        let minutes = Summary {
            content: content.into(),
            ..summary("minutes", items)
        };
        s.save_summary("r1", &minutes).unwrap();
        s.set_action_item_done("r1", "minutes", 0, &first, true)
            .unwrap();
        // A time that a new tick would not have.
        s.conn()
            .execute(
                "UPDATE action_items SET done_at = '2026-01-02' WHERE idx = 0",
                [],
            )
            .unwrap();
        s
    }

    fn item_states(summary: &Summary) -> Vec<(&str, bool)> {
        let items = summary.action_items.iter();
        items.map(|a| (a.text.as_str(), a.done)).collect()
    }

    #[test]
    fn an_edit_is_a_new_version_that_keeps_ticks_and_can_be_undone() {
        let s = store_with_minutes(EDITED_FROM, vec![todo("送る"), todo("書く")]);
        s.save_summary("r1", &summary("summary", vec![todo("別")]))
            .unwrap();
        let before = s.get_recording_detail("r1").unwrap().unwrap().summaries;

        let text = EDITED_FROM.replace("書く", "読む").replace("佐藤", "田中");
        let (id, saved) = s.edit_summary("r1", "minutes", EDITED_FROM, &text).unwrap();
        assert_eq!(saved.content, text);
        assert_eq!(item_states(&saved), [("送る", true), ("読む", false)]);
        assert_eq!(saved.action_items[0].assignee.as_deref(), Some("田中"));
        assert_eq!(done_ats(&s)[3].as_deref(), Some("2026-01-02"));
        let after = s.get_recording_detail("r1").unwrap().unwrap().summaries;
        assert_eq!(after, [saved, before[1].clone()]);

        let restored = s.restore_previous_summary("r1", "minutes", id).unwrap();
        assert_eq!(restored.as_ref(), Some(&before[0]));
        let undone = s.get_recording_detail("r1").unwrap().unwrap().summaries;
        assert_eq!(undone, before);
    }

    #[test]
    fn an_edit_keeps_each_tick_on_its_own_to_do() {
        // The first to-do of `from` is ticked.
        let ticks = |from: &[&str], to: &[&str]| -> Vec<bool> {
            let text = |items: &[&str]| format!("# やること\n- {}", items.join("\n- "));
            let (from, to) = (text(from), text(to));
            let items = crate::summarize::minutes::parse_action_items(&from);
            let s = store_with_minutes(&from, items);
            let saved = s.edit_summary("r1", "minutes", &from, &to).unwrap().1;
            saved.action_items.iter().map(|a| a.done).collect()
        };
        let (sato, tanaka) = ("確認する（担当: 佐藤）", "確認する（担当: 田中）");
        assert_eq!(ticks(&[sato, tanaka], &[tanaka]), [false]);
        assert_eq!(ticks(&[sato, tanaka], &[tanaka, sato]), [false, true]);
        assert_eq!(ticks(&[sato, tanaka], &["確認する"]), [false]);
        let (wrong, right) = ("資料を送るる", "資料を送る");
        let corrected = ticks(&[wrong, "書く"], &["読む", right, "書く"]);
        assert_eq!(corrected, [false, true, false]);
        assert_eq!(ticks(&["書く", "書く"], &["書く"]), [false]);
        // The owner is corrected, or a date is added beside a new to-do for somebody else.
        assert_eq!(ticks(&[sato], &[tanaka]), [true]);
        let dated = "確認する（担当: 佐藤、期限: 金曜）";
        assert_eq!(ticks(&[sato], &[tanaka, dated]), [false, true]);
        // Not clear which one is meant, or another to-do.
        assert_eq!(ticks(&["確認する"], &[sato, tanaka]), [false, false]);
        let (a, b, c) = ("資料Aを送る", "資料Bを送る", "資料Cを送る");
        assert_eq!(ticks(&[a, b], &[c]), [false]);
        assert_eq!(ticks(&[a, b], &[c, "資料Dを送る"]), [false, false]);
        assert_eq!(ticks(&[right], &["会場を予約する"]), [false]);
        let next = ["資料を送る（担当: 田中）"];
        assert_eq!(ticks(&["資料を作る（担当: 佐藤）"], &next), [false]);
        assert_eq!(ticks(&["資料を作る"], &next), [false]);
        // Two similar to-dos get an owner.
        let owned = ["資料Aを送る（担当: 田中）", "資料Bを送る（担当: 田中）"];
        assert_eq!(ticks(&[a, b], &owned), [true, false]);
        let quotes = ["見積書を田中さんに送る", "見積書を佐藤さんに送る"];
        let changed = ["見積書を佐藤さんへ送る", "見積書を鈴木さんに送る"];
        assert_eq!(ticks(&quotes, &changed), [false, false]);
    }

    #[test]
    fn an_edit_elsewhere_leaves_the_stored_to_dos_alone() {
        // Minutes from before #222 have to-dos in the text, but none are stored.
        let s = store_with_minutes(EDITED_FROM, vec![todo("送る")]);
        s.conn().execute("DELETE FROM action_items", []).unwrap();
        let text = EDITED_FROM.replace("出す", "出荷する");
        let saved = s.edit_summary("r1", "minutes", EDITED_FROM, &text);
        assert!(saved.unwrap().1.action_items.is_empty());
    }

    #[test]
    fn a_refused_edit_changes_nothing() {
        let s = store_with_minutes(EDITED_FROM, vec![todo("送る")]);
        let before = s.get_recording_detail("r1").unwrap().unwrap().summaries;
        for (template, from, text, key) in [
            ("minutes", "古い本文", "新しい本文", "error.summary.changed"),
            ("summary", EDITED_FROM, "本文", "error.summary.changed"),
            ("minutes", EDITED_FROM, " \n\u{3000}", "error.summary.empty"),
        ] {
            let refused = s.edit_summary("r1", template, from, text);
            assert!(matches!(refused, Err(CoreError::Db(m)) if m == key));
        }
        let after = s.get_recording_detail("r1").unwrap().unwrap().summaries;
        assert_eq!(after, before);
        let sql = "SELECT COUNT(*) FROM summaries";
        let rows: i64 = s.conn().query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn an_edit_keeps_the_exact_stale_number() {
        for stale in 0..=3i64 {
            let s = store_with_minutes(EDITED_FROM, vec![todo("送る")]);
            s.conn()
                .execute("UPDATE summaries SET stale = ?1", [stale])
                .unwrap();
            let (id, saved) = s
                .edit_summary("r1", "minutes", EDITED_FROM, "新しい本文")
                .unwrap();
            assert_eq!(saved.stale, stale != 0);
            let sql = "SELECT stale FROM summaries WHERE id = ?1";
            let kept: i64 = s.conn().query_row(sql, [id], |r| r.get(0)).unwrap();
            assert_eq!(kept, stale);
        }
    }

    #[test]
    fn an_edit_reads_the_to_dos_only_from_a_to_do_section() {
        let edit = |template: &str, from: &str, text: &str| {
            let s = store_with_minutes(from, vec![todo("送る"), todo("書く")]);
            s.conn()
                .execute("UPDATE summaries SET template_id = ?1", [template])
                .unwrap();
            s.edit_summary("r1", template, from, text).unwrap().1
        };
        let kept = [("送る", true), ("書く", false)];
        assert_eq!(item_states(&edit("minutes", "# 議題", "# 話題")), kept);
        let removed = edit("minutes", EDITED_FROM, "# 話題");
        assert!(removed.action_items.is_empty());
        let added = edit("minutes", "# 議題", "# To-dos\n- 読む\n- 送る");
        assert_eq!(item_states(&added), [("読む", false), ("送る", true)]);
        // Other templates never get to-dos from their text (Issue #318).
        let custom = edit("custom:1", EDITED_FROM, "# やること\n- 読む");
        assert_eq!(item_states(&custom), kept);
    }

    #[test]
    fn delete_cascades_children() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        s.save_summary(
            "r1",
            &summary(
                "minutes",
                vec![ActionItem {
                    text: "x".into(),
                    assignee: None,
                    due: None,
                    done: false,
                }],
            ),
        )
        .unwrap();
        s.delete_recording("r1").unwrap();
        assert!(s.get_recording_detail("r1").unwrap().is_none());
        assert_eq!(s.list_recordings().unwrap().len(), 0);
        // Empty child tables confirm cascading deletes.
        let conn = s.conn.lock().unwrap();
        let count = |t: &str| -> i64 {
            conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            (count("segments"), count("summaries"), count("action_items")),
            (0, 0, 0)
        );
    }

    #[test]
    fn missing_detail_is_none() {
        let s = SqliteStore::open_in_memory().unwrap();
        assert!(s.get_recording_detail("nope").unwrap().is_none());
    }

    // Speaker table (v3)

    fn transcript_with_speakers() -> Transcript {
        Transcript {
            language: Some("ja".into()),
            segments: vec![
                Segment {
                    idx: 0,
                    start_ms: 0,
                    end_ms: 1000,
                    text: "おはよう".into(),
                    speaker_id: Some("S1".into()),
                },
                Segment {
                    idx: 0,
                    start_ms: 1000,
                    end_ms: 2000,
                    text: "はい".into(),
                    speaker_id: Some("S2".into()),
                },
                Segment {
                    idx: 0,
                    start_ms: 2000,
                    end_ms: 3000,
                    text: "了解".into(),
                    speaker_id: Some("S1".into()),
                },
            ],
        }
    }

    fn speakers() -> Vec<Speaker> {
        vec![
            Speaker {
                id: "S1".into(),
                label: "話者1".into(),
                display_name: None,
            },
            Speaker {
                id: "S2".into(),
                label: "話者2".into(),
                display_name: None,
            },
        ]
    }

    #[test]
    fn speakers_roundtrip_ids_match_segments() {
        use std::collections::BTreeSet;
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.speakers.len(), 2);
        assert_eq!(d.speakers[0].id, "S1");
        assert_eq!(d.speakers[0].label, "話者1");
        assert!(d.speakers[0].display_name.is_none());
        // Every segment speaker must exist in speakers so the rename UI can reach it.
        //
        // The reverse generally fails. Only the most overlapping turn wins, so clusters can start
        // empty. Corrections can also empty a speaker, retained to preserve voiceprints and library
        // links for undo (Issue #19). This fixture initially uses every speaker.
        let seg_ids: BTreeSet<_> = d
            .transcript
            .segments
            .iter()
            .filter_map(|x| x.speaker_id.clone())
            .collect();
        let spk_ids: BTreeSet<_> = d.speakers.iter().map(|x| x.id.clone()).collect();
        assert_eq!(seg_ids, spk_ids);
    }

    #[test]
    fn set_segment_speaker_moves_one_utterance_only() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();

        // Move the second segment from S2 to S1.
        assert!(
            s.set_segment_speaker("r1", 1, Some("S1")).unwrap().changed,
            "変更したので true"
        );

        let d = s.get_recording_detail("r1").unwrap().unwrap();
        let got: Vec<_> = d
            .transcript
            .segments
            .iter()
            .map(|x| x.speaker_id.clone())
            .collect();
        assert_eq!(
            got,
            vec![Some("S1".into()), Some("S1".into()), Some("S1".into())],
            "指定した 1 件だけが変わる"
        );

        // API idx matches the array index.
        let idxs: Vec<u32> = d.transcript.segments.iter().map(|x| x.idx).collect();
        assert_eq!(idxs, vec![0, 1, 2]);

        // Keep empty S2 for undo.
        assert!(
            d.speakers.iter().any(|x| x.id == "S2"),
            "S2 の行が残っている"
        );

        // Unchanged text remains searchable.
        assert!(!s.search_recordings("はい").unwrap().is_empty());
    }

    #[test]
    fn set_segment_speaker_marks_summaries_stale() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();
        assert!(!s.get_recording_detail("r1").unwrap().unwrap().summaries[0].stale);

        assert!(s.set_segment_speaker("r1", 0, Some("S2")).unwrap().changed);

        // Speaker names appear in summaries, so corrections warrant regeneration.
        assert!(s.get_recording_detail("r1").unwrap().unwrap().summaries[0].stale);
    }

    #[test]
    fn set_segment_speaker_does_not_touch_other_recordings() {
        // Both recordings have S1. Only the recording_id filter protects against cross-recording
        // updates.
        let s = SqliteStore::open_in_memory().unwrap();
        for id in ["r1", "r2"] {
            s.save_recording(&rec(id), &transcript_with_speakers(), &speakers())
                .unwrap();
            s.save_summary(id, &summary("minutes", vec![])).unwrap();
        }

        s.set_segment_speaker("r1", 1, Some("S1")).unwrap();

        let d2 = s.get_recording_detail("r2").unwrap().unwrap();
        let got: Vec<_> = d2
            .transcript
            .segments
            .iter()
            .map(|x| x.speaker_id.clone())
            .collect();
        assert_eq!(
            got,
            vec![Some("S1".into()), Some("S2".into()), Some("S1".into())],
            "r2 は無傷"
        );
        assert!(!d2.summaries[0].stale, "r2 の要約も stale にしない");
    }

    #[test]
    fn set_segment_speaker_handles_speakerless_recording() {
        let s = SqliteStore::open_in_memory().unwrap();
        // Recording without diarization.
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();

        // Reject every speaker ID when there are no candidates.
        assert!(s.set_segment_speaker("r1", 0, Some("S1")).is_err());
        // Already NULL. Clearing it must leave summaries fresh.
        assert!(
            !s.set_segment_speaker("r1", 0, None).unwrap().changed,
            "None → None は no-op"
        );
        assert!(!s.get_recording_detail("r1").unwrap().unwrap().summaries[0].stale);
    }

    #[test]
    fn set_segment_speaker_same_value_is_noop() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();

        // Reselecting S1 at idx=0 must not prompt needless regeneration that takes minutes on a 7B
        // model.
        assert!(
            !s.set_segment_speaker("r1", 0, Some("S1")).unwrap().changed,
            "同値なので false"
        );

        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(!d.summaries[0].stale, "同値なら stale を立てない");
        assert_eq!(d.transcript.segments[0].speaker_id.as_deref(), Some("S1"));
    }

    #[test]
    fn set_segment_speaker_rejects_unknown_speaker_and_missing_segment() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();

        // Reject IDs absent from this recording to avoid speakers missing from the rename UI.
        assert!(s.set_segment_speaker("r1", 0, Some("S99")).is_err());
        // Reject missing segments so corrections cannot silently disappear.
        assert!(s.set_segment_speaker("r1", 999, Some("S1")).is_err());

        // The i18n key must start with error. after core_err strips the Display prefix.
        let e1 = s.set_segment_speaker("r1", 0, Some("S99")).unwrap_err();
        assert!(
            matches!(&e1, crate::error::CoreError::Db(m) if m == "error.speaker.unknown_for_recording")
        );
        let e2 = s.set_segment_speaker("r1", 999, Some("S1")).unwrap_err();
        assert!(matches!(&e2, crate::error::CoreError::Db(m) if m == "error.segment.not_found"));

        // Rejected edits leave data intact.
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[0].speaker_id.as_deref(), Some("S1"));
    }

    #[test]
    fn set_segment_speaker_can_clear_to_unknown() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        assert!(s.set_segment_speaker("r1", 0, None).unwrap().changed);
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(
            d.transcript.segments[0].speaker_id.is_none(),
            "話者不明へ戻せる"
        );
    }

    #[test]
    fn set_segment_new_speaker_creates_speaker_and_moves_one_segment() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();

        let sp = s
            .set_segment_new_speaker("r1", 1, crate::lang::Lang::Ja)
            .unwrap();
        assert_eq!(sp.id, "S3");
        assert_eq!(sp.label, "話者3");
        assert!(sp.display_name.is_none());

        let d = s.get_recording_detail("r1").unwrap().unwrap();
        let got: Vec<_> = d
            .transcript
            .segments
            .iter()
            .map(|x| x.speaker_id.clone())
            .collect();
        assert_eq!(
            got,
            vec![Some("S1".into()), Some("S3".into()), Some("S1".into())]
        );
        assert!(d
            .speakers
            .iter()
            .any(|x| x.id == "S3" && x.label == "話者3"));
        assert!(d.summaries[0].stale);

        // Named speakers receive consecutive numbers and follow existing label language,
        // independent of the English app setting.
        s.rename_speaker("r1", "S3", Some("佐藤")).unwrap();
        let sp2 = s
            .set_segment_new_speaker("r1", 0, crate::lang::Lang::En)
            .unwrap();
        assert_eq!((sp2.id.as_str(), sp2.label.as_str()), ("S4", "話者4"));
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        let s3 = d.speakers.iter().find(|x| x.id == "S3").unwrap();
        assert_eq!(s3.display_name.as_deref(), Some("佐藤"));
    }

    #[test]
    fn set_segment_new_speaker_rejects_missing_segment_without_side_effects() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();

        let e = s
            .set_segment_new_speaker("r1", 999, crate::lang::Lang::Ja)
            .unwrap_err();
        assert!(matches!(&e, crate::error::CoreError::Db(m) if m == "error.segment.not_found"));
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(d.speakers.is_empty());
        assert!(!d.summaries[0].stale);

        // With no speakers, start at S1 using the app language.
        let sp = s
            .set_segment_new_speaker("r1", 0, crate::lang::Lang::En)
            .unwrap();
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S1", "Speaker 1"));
    }

    #[test]
    fn set_segment_new_speaker_skips_ids_left_in_voiceprints_and_links() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_speaker_embeddings("r1", &[emb("S3", vec![1.0, 0.0], 60_000)], "titanet")
            .unwrap();
        s.add_library_speaker("P1", "Daichi").unwrap();
        // Reserve IDs retained by voiceprints (S3) or matches (S4).
        s.link_speaker("r1", "S4", "P1", 1.0).unwrap();
        let sp = s
            .set_segment_new_speaker("r1", 1, crate::lang::Lang::Ja)
            .unwrap();
        // Match label and ID numbers because summaries derive labels from IDs.
        assert_eq!(sp.id, "S5");
        assert_eq!(sp.label, "話者5");

        // Retranscription renumbers speakers, clearing voiceprints and links.
        s.replace_transcript("r1", &transcript_with_speakers(), &speakers())
            .unwrap();
        let sp = s
            .set_segment_new_speaker("r1", 1, crate::lang::Lang::Ja)
            .unwrap();
        assert_eq!(sp.id, "S3");
    }

    #[test]
    fn set_segment_new_speaker_labels_meeting_guests_after_existing_ones() {
        let s = SqliteStore::open_in_memory().unwrap();
        let mut r = rec("m1");
        r.source_type = SourceType::Live;
        let sps = vec![
            Speaker {
                id: crate::merge::SELF_SPEAKER_ID.into(),
                label: "You".into(),
                display_name: None,
            },
            Speaker {
                id: "S1".into(),
                label: "Guest 1".into(),
                display_name: None,
            },
            Speaker {
                id: "S2".into(),
                label: "Guest 2".into(),
                display_name: None,
            },
        ];
        s.save_recording(&r, &transcript_with_speakers(), &sps)
            .unwrap();

        let sp = s
            .set_segment_new_speaker("m1", 1, crate::lang::Lang::En)
            .unwrap();
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S3", "Guest 3"));
        // English meeting labels survive a switch to Japanese.
        let sp = s
            .set_segment_new_speaker("m1", 0, crate::lang::Lang::Ja)
            .unwrap();
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S4", "Guest 4"));
    }

    #[test]
    fn set_segment_new_speaker_keeps_meeting_self_lines_and_follows_label_form() {
        let s = SqliteStore::open_in_memory().unwrap();
        let mut r = rec("m1");
        r.source_type = SourceType::Live;
        let mut t = transcript_with_speakers();
        t.segments[0].speaker_id = Some(crate::merge::SELF_SPEAKER_ID.into());
        let sps = vec![
            Speaker {
                id: crate::merge::SELF_SPEAKER_ID.into(),
                label: "あなた".into(),
                display_name: None,
            },
            Speaker {
                id: "S1".into(),
                label: "相手1".into(),
                display_name: None,
            },
        ];
        s.save_recording(&r, &t, &sps).unwrap();
        // Do not move mic turns into remote speakers on a diarization rerun.
        let e = s
            .set_segment_new_speaker("m1", 0, crate::lang::Lang::Ja)
            .unwrap_err();
        assert!(matches!(&e, crate::error::CoreError::Db(m) if m == "error.segment.self_speaker"));
        let d = s.get_recording_detail("m1").unwrap().unwrap();
        assert_eq!(d.speakers.len(), 2);

        // Somebody new at the microphone is not on the other side.
        let sp = s
            .set_segment_new_speaker("m1", 1, crate::lang::Lang::Ja)
            .unwrap();
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S3", "相手3"));
        s.conn()
            .execute(
                "UPDATE speakers SET label = '同席者3' WHERE speaker_id = 'S3'",
                [],
            )
            .unwrap();
        let sp = s
            .set_segment_new_speaker("m1", 1, crate::lang::Lang::Ja)
            .unwrap();
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S4", "同席者4"));

        // System-only meetings use generic numbered speaker labels for new people too.
        let mut r2 = rec("m2");
        r2.source_type = SourceType::Live;
        s.save_recording(&r2, &transcript_with_speakers(), &speakers())
            .unwrap();
        let sp = s
            .set_segment_new_speaker("m2", 1, crate::lang::Lang::Ja)
            .unwrap();
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S3", "話者3"));
    }

    #[test]
    fn set_segment_speaker_drops_empty_speaker_made_by_someone_else() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        // Undoing a split removes the now-empty manual speaker (Issue #260).
        let sp = s
            .set_segment_new_speaker("r1", 1, crate::lang::Lang::Ja)
            .unwrap();
        let ch = s.set_segment_speaker("r1", 1, Some("S2")).unwrap();
        assert!(ch.changed);
        assert_eq!(ch.removed_speaker_id.as_deref(), Some(sp.id.as_str()));
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(!d.speakers.iter().any(|x| x.id == sp.id));

        // Keep named speakers even when empty.
        let sp = s
            .set_segment_new_speaker("r1", 1, crate::lang::Lang::Ja)
            .unwrap();
        s.rename_speaker("r1", &sp.id, Some("佐藤")).unwrap();
        let ch = s.set_segment_speaker("r1", 1, Some("S2")).unwrap();
        assert!(ch.removed_speaker_id.is_none());

        // Keep detected S2 for undo even without turns or a voiceprint.
        let ch = s.set_segment_speaker("r1", 1, Some("S1")).unwrap();
        assert!(ch.removed_speaker_id.is_none());
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(d.speakers.iter().any(|x| x.id == "S2"));
    }

    #[test]
    fn set_segment_new_speaker_reads_language_from_self_label_only_meeting() {
        let s = SqliteStore::open_in_memory().unwrap();
        let mut r = rec("m1");
        r.source_type = SourceType::Live;
        let mut t = transcript_with_speakers();
        t.segments[0].speaker_id = Some(crate::merge::SELF_SPEAKER_ID.into());
        t.segments[1].speaker_id = None;
        t.segments[2].speaker_id = None;
        let sps = vec![Speaker {
            id: crate::merge::SELF_SPEAKER_ID.into(),
            label: "あなた".into(),
            display_name: None,
        }];
        s.save_recording(&r, &t, &sps).unwrap();
        // With only a Japanese self label, start remote labels at 1 in Japanese even in the English
        // UI.
        let sp = s
            .set_segment_new_speaker("m1", 1, crate::lang::Lang::En)
            .unwrap();
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S1", "相手1"));
    }

    #[test]
    fn set_segment_new_speaker_skips_a_label_already_in_use() {
        let s = SqliteStore::open_in_memory().unwrap();
        // Labels may have gaps after rerunning diarization.
        let sps = vec![
            Speaker {
                id: "S1".into(),
                label: "話者1".into(),
                display_name: None,
            },
            Speaker {
                id: "S2".into(),
                label: "話者3".into(),
                display_name: None,
            },
        ];
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &sps)
            .unwrap();

        let sp = s
            .set_segment_new_speaker("r1", 1, crate::lang::Lang::Ja)
            .unwrap();
        // Match ID and label numbers so summary names agree with chips.
        assert_eq!((sp.id.as_str(), sp.label.as_str()), ("S4", "話者4"));
    }

    #[test]
    fn rename_speaker_persists_and_resets() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.rename_speaker("r1", "S1", Some("田中")).unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        let s1 = d.speakers.iter().find(|x| x.id == "S1").unwrap();
        assert_eq!(s1.display_name.as_deref(), Some("田中"));
        // None restores the default label.
        s.rename_speaker("r1", "S1", None).unwrap();
        let d2 = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(d2
            .speakers
            .iter()
            .find(|x| x.id == "S1")
            .unwrap()
            .display_name
            .is_none());
        // Unknown speakers update zero rows without error.
        s.rename_speaker("r1", "S9", Some("x")).unwrap();
    }

    #[test]
    fn rename_recording_persists_and_syncs_fts() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        // Renames appear in list and detail.
        s.rename_recording("r1", Some("週次定例ミーティング"))
            .unwrap();
        assert_eq!(
            s.get_recording_detail("r1")
                .unwrap()
                .unwrap()
                .recording
                .title
                .as_deref(),
            Some("週次定例ミーティング"),
        );
        // FTS finds only the new title.
        assert_eq!(s.search_recordings("週次定例").unwrap().len(), 1);
        assert_eq!(s.search_recordings("テスト録音").unwrap().len(), 0);
        // Whitespace becomes NULL (untitled). The body remains searchable.
        s.rename_recording("r1", Some("   ")).unwrap();
        assert!(s
            .get_recording_detail("r1")
            .unwrap()
            .unwrap()
            .recording
            .title
            .is_none());
        assert_eq!(s.search_recordings("週次定例").unwrap().len(), 0);
        // Missing recordings are a no-op.
        s.rename_recording("nope", Some("x")).unwrap();
    }

    #[test]
    fn delete_cascades_speakers() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.delete_recording("r1").unwrap();
        let conn = s.conn.lock().unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM speakers", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0); // Deletion cascades to speakers.
    }

    #[test]
    fn v2_database_migrates_and_loads_with_empty_speakers() {
        // Build a v2 database manually and migrate. Existing recordings must open with no speaker
        // rows.
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(DDL).unwrap();
        conn.execute_batch(DDL_FTS).unwrap();
        conn.execute(
            "INSERT INTO recordings (id, source_type, title, duration_ms, sample_rate, language, created_at)
             VALUES ('old', 'file', '旧録音', 1000, 16000, 'ja', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO segments (recording_id, idx, start_ms, end_ms, text, speaker_id)
             VALUES ('old', 0, 0, 1000, 'こんにちは', NULL)",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 2i64).unwrap();

        let s = SqliteStore::init(conn).unwrap();
        let d = s.get_recording_detail("old").unwrap().unwrap();
        assert!(
            d.speakers.is_empty(),
            "v2 録音は話者行ゼロ → 空 Vec（フロントは既定ラベルへ）"
        );
        assert_eq!(d.transcript.segments.len(), 1);
        assert_eq!(d.transcript.segments[0].speaker_id, None);
        // v6 adds recordings.mic_offset_ms; old rows read back as None.
        assert!(column_exists(&s.conn(), "recordings", "mic_offset_ms").unwrap());
        assert_eq!(s.get_mic_offset_ms("old").unwrap(), None);
        // v13 adds recordings.language_switches; old rows read back as no switches.
        assert!(column_exists(&s.conn(), "recordings", "language_switches").unwrap());
        assert!(s.get_language_switches("old").unwrap().is_empty());
    }

    /// Switches round-trip; a malformed list is refused, an empty one stored as NULL (#355).
    #[test]
    fn language_switches_round_trip_and_are_validated() {
        let sw = |at_ms, language: &str| LanguageSwitch {
            at_ms,
            language: language.into(),
        };
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("m")).unwrap();
        assert!(s.get_language_switches("m").unwrap().is_empty());
        let two = [sw(0, "ja"), sw(61_200, "en")];
        s.set_language_switches("m", &two).unwrap();
        assert_eq!(s.get_language_switches("m").unwrap(), two);
        for bad in [
            vec![sw(5, "ja"), sw(10, "en")],
            vec![sw(0, "ja"), sw(10, "en"), sw(10, "ja")],
            vec![sw(0, "ja"), sw(10, "fr")],
            (0..501).map(|i| sw(i, "ja")).collect(),
        ] {
            assert!(s.set_language_switches("m", &bad).is_err());
        }
        assert_eq!(s.get_language_switches("m").unwrap(), two);
        // Switched before the first sample: one language, which can differ from Settings.
        s.set_language_switches("m", &[sw(0, "en")]).unwrap();
        assert_eq!(s.get_language_switches("m").unwrap(), [sw(0, "en")]);
        s.set_language_switches("m", &[]).unwrap();
        assert!(s.get_language_switches("m").unwrap().is_empty());
    }

    /// The meeting start offset round-trips, is None until set, and setting it for a
    /// missing recording is a no-op (Issue #65).
    #[test]
    fn mic_offset_round_trips() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("m")).unwrap();
        assert_eq!(s.get_mic_offset_ms("m").unwrap(), None);
        s.set_mic_offset_ms("m", 640).unwrap();
        assert_eq!(s.get_mic_offset_ms("m").unwrap(), Some(640));
        s.set_mic_offset_ms("m", -25).unwrap();
        assert_eq!(s.get_mic_offset_ms("m").unwrap(), Some(-25));
        s.set_mic_offset_ms("missing", 1).unwrap();
        assert_eq!(s.get_mic_offset_ms("missing").unwrap(), None);
    }

    // Recording-only inserts and reprocessing (ADR-0024)

    #[test]
    fn insert_only_then_replace_transcript_fills_body_and_duration() {
        let s = SqliteStore::open_in_memory().unwrap();
        // File import starts with a recording row and zero duration.
        let mut r = rec("r1");
        r.duration_ms = 0;
        s.insert_recording_only(&r).unwrap();
        // Details include an empty transcript. Only the title is searchable.
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(d.transcript.segments.is_empty());
        assert!(d.transcript.language.is_none());
        // Index the title immediately with an empty body.
        assert_eq!(s.search_recordings("テスト録音").unwrap().len(), 1);
        assert_eq!(s.search_recordings("会議の").unwrap().len(), 0); // No body yet
                                                                     // Replace on transcription
                                                                     // completion.
        s.replace_transcript("r1", &transcript_jp(), &[]).unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments.len(), 2);
        assert_eq!(d.transcript.language.as_deref(), Some("ja"));
        // Infer the missing duration from the last segment end (2000 ms).
        assert_eq!(d.recording.duration_ms, 2000);
        // The body is now searchable.
        assert_eq!(s.search_recordings("会議の").unwrap().len(), 1);
    }

    #[test]
    fn replace_transcript_preserves_known_duration() {
        // Preserve known mic or meeting duration regardless of the last segment.
        let s = SqliteStore::open_in_memory().unwrap();
        let mut r = rec("r1");
        r.duration_ms = 999_999;
        s.insert_recording_only(&r).unwrap();
        s.replace_transcript("r1", &transcript(), &[]).unwrap();
        assert_eq!(
            s.get_recording_detail("r1")
                .unwrap()
                .unwrap()
                .recording
                .duration_ms,
            999_999
        );
    }

    fn fts_row(s: &SqliteStore, id: &str) -> (Option<String>, String) {
        let conn = s.conn.lock().unwrap();
        conn.query_row(
            "SELECT title, body FROM rec_fts WHERE recording_id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    }

    #[test]
    fn update_segment_text_rewrites_one_line_and_search() {
        let s = SqliteStore::open_in_memory().unwrap();
        for id in ["r1", "r2"] {
            s.save_recording(&rec(id), &transcript_with_speakers(), &speakers())
                .unwrap();
            s.save_summary(id, &summary("minutes", vec![])).unwrap();
        }
        let before = s.get_recording_detail("r1").unwrap().unwrap();

        // Collapse line breaks to a space and trim.
        assert!(s
            .update_segment_text("r1", 1, "  承知しました\r\n 次の議題へ\n")
            .unwrap());

        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[1].text, "承知しました 次の議題へ");
        for (a, b) in before
            .transcript
            .segments
            .iter()
            .zip(&d.transcript.segments)
        {
            assert_eq!(
                (a.start_ms, a.end_ms, &a.speaker_id),
                (b.start_ms, b.end_ms, &b.speaker_id),
                "時刻・話者は変えない"
            );
        }
        assert_eq!(d.transcript.segments[0].text, "おはよう");
        assert_eq!(d.transcript.segments[2].text, "了解");
        assert!(d.summaries[0].stale);

        let (title, body) = fts_row(&s, "r1");
        assert_eq!(title.as_deref(), Some("テスト録音"));
        assert_eq!(body, "おはよう\n承知しました 次の議題へ\n了解");
        let hits = s.search_recordings("承知しました").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].recording.id, "r1");
        let old: Vec<_> = s
            .search_recordings("はい")
            .unwrap()
            .into_iter()
            .map(|h| h.recording.id)
            .collect();
        assert_eq!(old, vec!["r2".to_string()], "旧本文は r1 では見つからない");

        // Other recordings remain intact.
        let d2 = s.get_recording_detail("r2").unwrap().unwrap();
        assert_eq!(d2.transcript.segments[1].text, "はい");
        assert!(!d2.summaries[0].stale);
        assert_eq!(fts_row(&s, "r2").1, "おはよう\nはい\n了解");

        // Corrections survive diarization on the stored text.
        let t = d.transcript.clone();
        s.replace_speaker_assignments("r1", &t, &speakers(), &[], "titanet", &[])
            .unwrap();
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[1].text, "承知しました 次の議題へ");
        assert_eq!(s.search_recordings("承知しました").unwrap().len(), 1);
    }

    #[test]
    fn update_segment_text_same_text_is_noop() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();
        assert!(!s.update_segment_text("r1", 1, " はい \n").unwrap());
        assert!(!s.get_recording_detail("r1").unwrap().unwrap().summaries[0].stale);
    }

    #[test]
    fn update_segment_text_rejects_empty_text_and_missing_line() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();

        let e = s.update_segment_text("r1", 1, " \r\n\t ").unwrap_err();
        assert!(matches!(&e, crate::error::CoreError::Db(m) if m == "error.segment.empty_text"));
        let e = s.update_segment_text("r1", 999, "新しい本文").unwrap_err();
        assert!(matches!(&e, crate::error::CoreError::Db(m) if m == "error.segment.not_found"));
        let e = s
            .update_segment_text("missing", 0, "新しい本文")
            .unwrap_err();
        assert!(matches!(&e, crate::error::CoreError::Db(m) if m == "error.segment.not_found"));

        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[1].text, "はい");
        assert!(!d.summaries[0].stale);
        assert_eq!(fts_row(&s, "r1").1, "おはよう\nはい\n了解");
    }

    #[test]
    fn update_segment_text_flattens_unicode_line_breaks() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        assert!(s
            .update_segment_text("r1", 1, "a\u{b}b\u{c}c\u{85}d\u{2028}e\u{2029}f")
            .unwrap());
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[1].text, "a b c d e f");
    }

    pub(super) fn edit(idx: u32, before: &str, after: &str) -> SegmentTextEdit {
        SegmentTextEdit {
            idx,
            before: before.into(),
            after: after.into(),
        }
    }

    #[test]
    fn update_segment_texts_saves_several_lines_and_swapping_undoes_it() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();
        let lines = |s: &SqliteStore| -> Vec<_> {
            let d = s.get_recording_detail("r1").unwrap().unwrap();
            let segments = d.transcript.segments.into_iter();
            segments
                .map(|x| (x.text, x.start_ms, x.end_ms, x.speaker_id))
                .collect()
        };
        let old = lines(&s);

        // The same text is no change and leaves the summaries fresh.
        let same = [edit(0, "おはよう", " おはよう\n"), edit(1, "はい", "はい")];
        assert_eq!(s.update_segment_texts("r1", &same).unwrap(), 0);
        assert!(!s.get_recording_detail("r1").unwrap().unwrap().summaries[0].stale);

        let edits = [
            edit(2, "了解", " 承知\nしました "),
            edit(1, "はい", "はい"),
            edit(0, "おはよう", "こんにちは"),
        ];
        assert_eq!(s.update_segment_texts("r1", &edits).unwrap(), 2);
        // Times and speakers stay.
        let mut expected = old.clone();
        expected[0].0 = "こんにちは".into();
        expected[2].0 = "承知 しました".into();
        assert_eq!(lines(&s), expected);
        assert!(s.get_recording_detail("r1").unwrap().unwrap().summaries[0].stale);
        assert_eq!(s.search_recordings("こんにちは").unwrap().len(), 1);
        assert!(s.search_recordings("おはよう").unwrap().is_empty());

        let undo = edits.map(|e| edit(e.idx, &e.after, &e.before));
        assert_eq!(s.update_segment_texts("r1", &undo).unwrap(), 2);
        assert_eq!(lines(&s), old);
        assert_eq!(fts_row(&s, "r1").1, "おはよう\nはい\n了解");
    }

    #[test]
    fn update_segment_texts_saves_nothing_when_one_line_is_refused() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();
        for (bad, key) in [
            (edit(1, "いいえ", "ええ"), "error.segment.changed"),
            // The same line twice.
            (edit(0, "おはよう", "こんばんは"), "error.segment.changed"),
            (edit(9, "はい", "ええ"), "error.segment.not_found"),
            (edit(1, "はい", " \n "), "error.segment.empty_text"),
        ] {
            let edits = [edit(0, "おはよう", "こんにちは"), bad];
            let e = s.update_segment_texts("r1", &edits).unwrap_err();
            assert!(matches!(&e, crate::error::CoreError::Db(m) if m == key));
            let d = s.get_recording_detail("r1").unwrap().unwrap();
            assert_eq!(d.transcript.segments[0].text, "おはよう");
            assert!(!d.summaries[0].stale);
            assert_eq!(fts_row(&s, "r1").1, "おはよう\nはい\n了解");
        }
    }

    #[test]
    fn update_segment_text_refuses_while_a_job_is_active() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();
        let p = JobParams {
            diarize: true,
            stt_lang: Some("ja".into()),
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
            lang: "ja".into(),
        };
        let busy = |e: crate::error::CoreError| matches!(&e, crate::error::CoreError::Db(m) if m == "error.segment.busy");

        // Reject edits while queued without changing data.
        s.enqueue_job("j1", "r1", "diarize", &p).unwrap();
        assert!(busy(
            s.update_segment_text("r1", 1, "新しい本文").unwrap_err()
        ));
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[1].text, "はい");
        assert!(!d.summaries[0].stale);
        assert_eq!(fts_row(&s, "r1").1, "おはよう\nはい\n了解");

        // Likewise while running.
        s.set_job_running("j1").unwrap();
        assert!(busy(
            s.update_segment_text("r1", 1, "新しい本文").unwrap_err()
        ));

        let edits = [edit(1, "はい", "新しい本文")];
        assert!(busy(s.update_segment_texts("r1", &edits).unwrap_err()));

        // Ignore finished jobs and title jobs.
        s.set_job_done("j1").unwrap();
        s.enqueue_job("j2", "r1", TITLE_JOB_KIND, &p).unwrap();
        assert!(s.update_segment_text("r1", 1, "新しい本文").unwrap());
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[1].text, "新しい本文");

        // Ignore running translations too (ADR-0062).
        s.enqueue_job("j3", "r1", TRANSLATE_JOB_KIND, &p).unwrap();
        s.set_job_running("j3").unwrap();
        assert!(s.update_segment_text("r1", 1, "訳の最中の訂正").unwrap());
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert_eq!(d.transcript.segments[1].text, "訳の最中の訂正");
        assert!(d.active_job.is_none());
    }

    #[test]
    fn save_summary_for_transcript_marks_stale_when_lines_changed() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        let stored_stale =
            |s: &SqliteStore| s.get_recording_detail("r1").unwrap().unwrap().summaries[0].stale;

        // Unchanged text is current.
        let read = s.get_recording_detail("r1").unwrap().unwrap().transcript;
        let (_, saved) = s
            .save_summary_for_transcript("r1", &summary("minutes", vec![]), &read, &[])
            .unwrap();
        assert!(!saved.stale);
        assert!(!stored_stale(&s));

        // A subsequent line edit invalidates the snapshot.
        let read = s.get_recording_detail("r1").unwrap().unwrap().transcript;
        assert!(s.update_segment_text("r1", 1, "新しい本文").unwrap());
        let (_, saved) = s
            .save_summary_for_transcript("r1", &summary("minutes", vec![]), &read, &[])
            .unwrap();
        assert!(saved.stale);
        assert!(stored_stale(&s));

        // A subsequent speaker correction invalidates the snapshot.
        let read = s.get_recording_detail("r1").unwrap().unwrap().transcript;
        assert!(s.set_segment_speaker("r1", 0, Some("S2")).unwrap().changed);
        let (_, saved) = s
            .save_summary_for_transcript("r1", &summary("minutes", vec![]), &read, &[])
            .unwrap();
        assert!(saved.stale);
        assert!(stored_stale(&s));
    }

    #[test]
    fn save_summary_for_transcript_without_segments_is_current() {
        let s = SqliteStore::open_in_memory().unwrap();
        let empty = Transcript {
            language: Some("ja".into()),
            segments: vec![],
        };
        s.save_recording(&rec("r1"), &empty, &[]).unwrap();
        let (id, saved) = s
            .save_summary_for_transcript("r1", &summary("minutes", vec![]), &empty, &[])
            .unwrap();
        assert!(!saved.stale);
        let d = s.get_recording_detail("r1").unwrap().unwrap();
        assert!(!d.summaries[0].stale);
        assert!(id > 0);
    }

    #[test]
    fn replace_speaker_assignments_carries_names_and_marks_stale() {
        let s = SqliteStore::open_in_memory().unwrap();
        // Save S1/S2, voiceprints and a summary, then rename S1.
        s.save_recording(&rec("r1"), &transcript_with_speakers(), &speakers())
            .unwrap();
        s.save_speaker_embeddings(
            "r1",
            &[
                emb("S1", vec![1.0, 0.0], 60_000),
                emb("S2", vec![0.0, 1.0], 60_000),
            ],
            "titanet",
        )
        .unwrap();
        s.save_summary("r1", &summary("minutes", vec![])).unwrap();
        s.rename_speaker("r1", "S1", Some("田中")).unwrap();

        // Rerun with reversed voiceprints N1/N2 and compute carryover from stored voiceprints.
        let old = s.get_speaker_embeddings("r1").unwrap();
        assert_eq!(old.len(), 2);
        let new_speakers = vec![
            Speaker {
                id: "N1".into(),
                label: "話者1".into(),
                display_name: None,
            },
            Speaker {
                id: "N2".into(),
                label: "話者2".into(),
                display_name: None,
            },
        ];
        let new_emb = [
            emb("N1", vec![0.0, 1.0], 50_000),
            emb("N2", vec![1.0, 0.0], 50_000),
        ];
        // N2 matches S1 (Tanaka).
        let old_pairs: Vec<_> = old
            .iter()
            .map(|voice| {
                (
                    Speaker {
                        id: voice.speaker_id.clone(),
                        label: String::new(),
                        display_name: if voice.speaker_id == "S1" {
                            Some("田中".into())
                        } else {
                            None
                        },
                    },
                    voice.vector.clone(),
                )
            })
            .collect();
        let new_pairs: Vec<_> = new_emb
            .iter()
            .map(|e| {
                (
                    Speaker {
                        id: e.speaker_id.clone(),
                        label: String::new(),
                        display_name: None,
                    },
                    e.vector.clone(),
                )
            })
            .collect();
        let remap = crate::diarization::carry_display_names(&old_pairs, &new_pairs, 0.7);

        // Reassign to N1/N2 without changing text.
        let mut t = transcript_with_speakers();
        for seg in t.segments.iter_mut() {
            seg.speaker_id = Some(if seg.speaker_id.as_deref() == Some("S1") {
                "N2".into()
            } else {
                "N1".into()
            });
        }
        s.replace_speaker_assignments("r1", &t, &new_speakers, &new_emb, "titanet", &remap)
            .unwrap();

        let d = s.get_recording_detail("r1").unwrap().unwrap();
        // N2 inherits Tanaka.
        let n2 = d.speakers.iter().find(|x| x.id == "N2").unwrap();
        assert_eq!(n2.display_name.as_deref(), Some("田中"));
        assert!(d
            .speakers
            .iter()
            .find(|x| x.id == "N1")
            .unwrap()
            .display_name
            .is_none());
        // Segment speaker IDs changed.
        let ids: std::collections::BTreeSet<_> = d
            .transcript
            .segments
            .iter()
            .filter_map(|x| x.speaker_id.clone())
            .collect();
        assert_eq!(
            ids,
            ["N1".to_string(), "N2".to_string()].into_iter().collect()
        );
        // Existing summaries are stale.
        assert!(d.summaries[0].stale);
        // N1/N2 voiceprints replace S1/S2.
        let embs: std::collections::BTreeSet<_> = s
            .get_speaker_embeddings("r1")
            .unwrap()
            .into_iter()
            .map(|voice| voice.speaker_id)
            .collect();
        assert_eq!(
            embs,
            ["N1".to_string(), "N2".to_string()].into_iter().collect()
        );
    }

    /// Re-diarizing a meeting keeps the user's own library link; remote links are recomputed.
    #[test]
    fn replace_speaker_assignments_keeps_the_self_library_link() {
        let s = SqliteStore::open_in_memory().unwrap();
        let me = Speaker {
            id: crate::merge::SELF_SPEAKER_ID.into(),
            label: "あなた".into(),
            display_name: None,
        };
        let guest = Speaker {
            id: "S1".into(),
            label: "相手1".into(),
            display_name: None,
        };
        let mut t = transcript_with_speakers();
        t.segments[0].speaker_id = Some(me.id.clone());
        s.save_recording(&rec("r1"), &t, &[me.clone(), guest.clone()])
            .unwrap();
        s.add_library_speaker("p1", "本人").unwrap();
        s.add_library_speaker("p2", "相手").unwrap();
        s.link_speaker("r1", &me.id, "p1", 1.0).unwrap();
        s.link_speaker("r1", "S1", "p2", 1.0).unwrap();

        s.replace_speaker_assignments("r1", &t, &[me, guest], &[], "titanet", &[])
            .unwrap();

        let linked: Vec<String> = s
            .conn()
            .prepare("SELECT speaker_id FROM speaker_matches WHERE recording_id = 'r1'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(linked, vec![crate::merge::SELF_SPEAKER_ID.to_string()]);
    }

    #[test]
    fn migrate_v4_to_v5_adds_jobs_and_stale_idempotent() {
        // Migrate a v4 fixture through v5.
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(DDL).unwrap();
        conn.execute_batch(DDL_FTS).unwrap();
        conn.execute_batch(DDL_SPEAKERS).unwrap();
        conn.execute_batch(DDL_SPEAKER_LIBRARY).unwrap();
        conn.execute(
            "INSERT INTO recordings (id, source_type, title, duration_ms, sample_rate, language, created_at)
             VALUES ('r1','mic','旧',1000,16000,'ja','2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO summaries (recording_id, template_id, content) VALUES ('r1','minutes','本文')",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 4i64).unwrap();

        migrate(&conn).unwrap();
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        // Jobs table exists.
        assert!(column_exists(&conn, "jobs", "status").unwrap());
        // Existing summaries default to stale=0.
        assert!(column_exists(&conn, "summaries", "stale").unwrap());
        let stale: i64 = conn
            .query_row(
                "SELECT stale FROM summaries WHERE recording_id='r1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stale, 0);
        // Reset user_version to 4 and rerun. column_exists prevents a duplicate ALTER TABLE.
        conn.pragma_update(None, "user_version", 4i64).unwrap();
        migrate(&conn).unwrap();
        assert!(column_exists(&conn, "summaries", "stale").unwrap());
    }

    // Read-only access for MCP

    /// Return a temporary database path after clearing old database and WAL side files.
    pub(super) fn tmp_db_path(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("mojiroku_ro_test_{name}.db"));
        for suf in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suf}", p.display()));
        }
        p
    }
    pub(super) fn cleanup_db(p: &std::path::Path) {
        for suf in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suf}", p.display()));
        }
    }

    #[test]
    fn open_readonly_reads_wal_db_written_by_open() {
        // Read a migrated WAL database from a separate connection. Guard against missing side files
        // with a read-write OS handle.
        let path = tmp_db_path("roundtrip");
        {
            let s = SqliteStore::open(&path).unwrap();
            s.save_recording(&rec("r1"), &transcript(), &[]).unwrap();
        }
        let ro = SqliteStore::open_readonly(&path).unwrap();
        let list = ro.list_recordings().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "r1");
        cleanup_db(&path);
    }

    #[test]
    fn open_readonly_does_not_migrate_v2_db() {
        // On-disk v2 database without speakers.
        let path = tmp_db_path("v2_no_migrate");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(DDL).unwrap();
            conn.execute_batch(DDL_FTS).unwrap();
            conn.execute(
                "INSERT INTO recordings (id, source_type, title, duration_ms, sample_rate, language, created_at)
                 VALUES ('old','file','旧録音',1000,16000,'ja','2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO segments (recording_id, idx, start_ms, end_ms, text, speaker_id)
                 VALUES ('old',0,0,1000,'こんにちは',NULL)",
                [],
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 2i64).unwrap();
        }
        let s = SqliteStore::open_readonly(&path).unwrap();
        // Read succeeds with an empty speaker list.
        let d = s.get_recording_detail("old").unwrap().unwrap();
        assert!(d.speakers.is_empty());
        assert_eq!(d.transcript.segments.len(), 1);
        // open_readonly must preserve user_version.
        let v: i64 = s
            .conn
            .lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 2, "open_readonly はスキーマ/バージョンを一切変えない");
        cleanup_db(&path);
    }

    #[test]
    fn open_readonly_rejects_writes() {
        // PRAGMA query_only rejects accidental writes from future MCP tools.
        let path = tmp_db_path("ro-write");
        {
            let s = SqliteStore::open(&path).unwrap();
            drop(s);
        }
        let s = SqliteStore::open_readonly(&path).unwrap();
        let conn = s.conn();
        let err = conn.execute(
            "INSERT INTO speaker_library (id, name) VALUES ('x', 'y')",
            [],
        );
        assert!(err.is_err(), "query_only 接続からの書き込みは拒否される");
        cleanup_db(&path);
    }

    #[test]
    fn open_readonly_rejects_newer_schema() {
        // Reject future schemas to avoid misreads.
        let path = tmp_db_path("newer");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(DDL).unwrap();
            conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }
        assert!(
            SqliteStore::open_readonly(&path).is_err(),
            "未来スキーマは Err（mojiroku-mcp 更新を促す）"
        );
        cleanup_db(&path);
    }

    // Full-text search (FTS5)

    /// Japanese text long enough for a trigram.
    fn transcript_jp() -> Transcript {
        Transcript {
            language: Some("ja".into()),
            segments: vec![
                Segment {
                    idx: 0,
                    start_ms: 0,
                    end_ms: 1000,
                    text: "今日の会議の議題".into(),
                    speaker_id: None,
                },
                Segment {
                    idx: 0,
                    start_ms: 1000,
                    end_ms: 2000,
                    text: "来期の予算について話す".into(),
                    speaker_id: None,
                },
            ],
        }
    }

    fn rec_titled(id: &str, title: Option<&str>) -> Recording {
        Recording {
            id: id.to_string(),
            source_type: SourceType::File,
            title: title.map(|t| t.to_string()),
            duration_ms: 1000,
            sample_rate: 16000,
            created_at: "2026-06-24T10:00:00Z".into(),
        }
    }

    /// Verify bundled rusqlite includes FTS5 with trigram support.
    #[test]
    fn fts5_trigram_is_available() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE VIRTUAL TABLE t USING fts5(x, tokenize='trigram');")
            .expect("bundled SQLite must support FTS5 trigram");
    }

    #[test]
    fn search_japanese_substring_fts_and_like() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec_titled("r1", Some("定例会")), &transcript_jp(), &[])
            .unwrap();
        // Three characters use FTS
        let hits = s.search_recordings("会議の").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].recording.id, "r1");
        // Snippet highlights the match in brackets.
        assert!(
            hits[0].snippet.contains("[会議の]"),
            "snippet = {:?}",
            hits[0].snippet
        );
        // Two characters use LIKE
        let hits = s.search_recordings("会議").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].recording.id, "r1");
    }

    #[test]
    fn search_dedupes_per_recording() {
        let s = SqliteStore::open_in_memory().unwrap();
        // Several segments contain the word for budget.
        let t = Transcript {
            language: Some("ja".into()),
            segments: vec![
                Segment {
                    idx: 0,
                    start_ms: 0,
                    end_ms: 1000,
                    text: "予算の確認".into(),
                    speaker_id: None,
                },
                Segment {
                    idx: 0,
                    start_ms: 1000,
                    end_ms: 2000,
                    text: "予算の承認".into(),
                    speaker_id: None,
                },
            ],
        };
        s.save_recording(&rec_titled("r1", None), &t, &[]).unwrap();
        let hits = s.search_recordings("予算の").unwrap();
        assert_eq!(hits.len(), 1, "1 録音 = 1 行なので重複しない");
    }

    #[test]
    fn search_matches_title_only() {
        let s = SqliteStore::open_in_memory().unwrap();
        // Only the title contains the word for sales.
        let t = Transcript {
            language: Some("ja".into()),
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 1000,
                text: "雑談のみ".into(),
                speaker_id: None,
            }],
        };
        s.save_recording(&rec_titled("r1", Some("営業ミーティング")), &t, &[])
            .unwrap();
        let hits = s.search_recordings("営業ミ").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].recording.id, "r1");
    }

    #[test]
    fn search_filters_across_recordings() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec_titled("r1", None), &transcript_jp(), &[])
            .unwrap();
        let other = Transcript {
            language: Some("ja".into()),
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 1000,
                text: "週末の買い物リスト".into(),
                speaker_id: None,
            }],
        };
        s.save_recording(&rec_titled("r2", None), &other, &[])
            .unwrap();
        let hits = s.search_recordings("会議の").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].recording.id, "r1");
    }

    #[test]
    fn search_gone_after_delete() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec_titled("r1", None), &transcript_jp(), &[])
            .unwrap();
        assert_eq!(s.search_recordings("会議の").unwrap().len(), 1);
        s.delete_recording("r1").unwrap();
        assert_eq!(s.search_recordings("会議の").unwrap().len(), 0);
        // Empty rec_fts confirms synchronization.
        let conn = s.conn.lock().unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM rec_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn search_empty_query_is_empty() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec_titled("r1", None), &transcript_jp(), &[])
            .unwrap();
        assert!(s.search_recordings("").unwrap().is_empty());
        assert!(s.search_recordings("   ").unwrap().is_empty());
    }

    #[test]
    fn search_escapes_match_operators() {
        let s = SqliteStore::open_in_memory().unwrap();
        let t = Transcript {
            language: Some("ja".into()),
            segments: vec![Segment {
                idx: 0,
                start_ms: 0,
                end_ms: 1000,
                text: r#"foo AND "bar" baz"#.into(),
                speaker_id: None,
            }],
        };
        s.save_recording(&rec_titled("r1", None), &t, &[]).unwrap();
        // Operators and quotes should match literally without syntax errors.
        let hits = s.search_recordings(r#"AND "bar""#).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].recording.id, "r1");
    }

    /// The one-time v1 to v2 backfill is critical. Missing it silently excludes old recordings
    /// while new ones still appear through save_recording.
    #[test]
    fn migrate_v1_to_v2_backfills_existing_data() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(DDL).unwrap(); // v1 without rec_fts
        conn.pragma_update(None, "user_version", 1).unwrap(); // Simulate an existing user
        conn.execute(
            "INSERT INTO recordings (id, source_type, title, duration_ms, sample_rate, language, created_at)
             VALUES ('r1', 'file', '会議メモ', 1000, 16000, 'ja', '2026-06-24T10:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO segments (recording_id, idx, start_ms, end_ms, text, speaker_id)
             VALUES ('r1', 0, 0, 1000, '今日の会議の議題', NULL)",
            [],
        )
        .unwrap();

        migrate(&conn).unwrap(); // Exercise the real upgrade path

        // Migrate all the way to current. MATCH below checks backfill.
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM rec_fts WHERE rec_fts MATCH '\"会議の\"'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "旧録音が backfill で検索可能になること");
    }

    #[test]
    fn backfill_reconstructs_fts() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.save_recording(&rec_titled("r1", Some("会議メモ")), &transcript_jp(), &[])
            .unwrap();
        let conn = s.conn.lock().unwrap();
        // Rebuild an emptied rec_fts and verify a hit.
        conn.execute("DELETE FROM rec_fts", []).unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM rec_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
        backfill_fts(&conn).unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM rec_fts WHERE rec_fts MATCH '\"会議の\"'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn recording_rows_carry_state_for_the_history_list() {
        let s = SqliteStore::open_in_memory().unwrap();
        // Transcribed with one summary
        let mut done = rec("done");
        done.created_at = "2026-06-24T12:00:00Z".into();
        s.save_recording(&done, &transcript(), &[]).unwrap();
        s.save_summary("done", &summary("minutes", vec![])).unwrap();
        // Audio only, no jobs
        let mut bare = rec("bare");
        bare.created_at = "2026-06-24T11:00:00Z".into();
        s.insert_recording_only(&bare).unwrap();
        // Retry running after failure
        let mut retry = rec("retry");
        retry.created_at = "2026-06-24T10:00:00Z".into();
        s.insert_recording_only(&retry).unwrap();
        let p = JobParams {
            diarize: false,
            stt_lang: None,
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
            lang: "ja".into(),
        };
        s.enqueue_job("j1", "retry", "transcribe", &p).unwrap();
        s.set_job_failed("j1", "error.job.no_audio").unwrap();
        s.enqueue_job("j2", "retry", "transcribe", &p).unwrap();
        // Still failed
        let mut failed = rec("failed");
        failed.created_at = "2026-06-24T09:00:00Z".into();
        s.insert_recording_only(&failed).unwrap();
        s.enqueue_job("j3", "failed", "diarize", &p).unwrap();
        s.set_job_failed("j3", "error.job.no_speakers_found")
            .unwrap();
        // Title generation does not affect recording status (Issue #4).
        s.enqueue_job("j4", "done", TITLE_JOB_KIND, &p).unwrap();
        s.enqueue_job("j5", "failed", TITLE_JOB_KIND, &p).unwrap();

        let rows = s.list_recording_rows().unwrap();
        let ids: Vec<_> = rows.iter().map(|r| r.recording.id.as_str()).collect();
        assert_eq!(ids, ["done", "bare", "retry", "failed"], "newest first");
        assert_eq!((rows[0].segment_count, rows[0].summary_count), (3, 1));
        assert_eq!(rows[0].latest_job, None);
        assert_eq!(
            (rows[1].segment_count, rows[1].latest_job.clone()),
            (0, None)
        );
        let latest = rows[2].latest_job.as_ref().unwrap();
        assert_eq!(
            latest.status, "pending",
            "the retry, not the earlier failure"
        );
        let failed = rows[3].latest_job.as_ref().unwrap();
        assert_eq!(
            (failed.kind.as_str(), failed.status.as_str()),
            ("diarize", "failed")
        );
        assert_eq!(failed.error.as_deref(), Some("error.job.no_speakers_found"));
    }

    #[test]
    fn recording_rows_have_the_people_of_the_library() {
        let s = SqliteStore::open_in_memory().unwrap();
        for id in ["a", "b", "c"] {
            s.save_recording(&rec(id), &transcript(), &[]).unwrap();
        }
        s.add_library_speaker("P1", "Kim").unwrap();
        s.add_library_speaker("P2", "Lee").unwrap();
        // Two voices of one person are one person.
        s.link_speaker("a", "S1", "P1", 1.0).unwrap();
        s.link_speaker("a", "S2", "P1", 1.0).unwrap();
        s.link_speaker("b", "S1", "P2", 1.0).unwrap();
        s.link_speaker("b", "S2", "P1", 1.0).unwrap();
        let people = |id: &str| {
            let rows = s.list_recording_rows().unwrap();
            let row = rows.into_iter().find(|r| r.recording.id == id);
            row.unwrap().people
        };
        assert_eq!(people("a"), ["P1"]);
        assert_eq!(people("b"), ["P1", "P2"]);
        assert!(people("c").is_empty());
        assert_eq!(s.list_library_speakers().unwrap()[0].identified_count, 2);
        s.delete_library_speaker("P1").unwrap();
        assert_eq!(people("b"), ["P2"]);
    }

    #[test]
    fn list_recording_rows_ignores_a_failed_translation() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_recording_only(&rec("r1")).unwrap();
        let p = JobParams {
            diarize: false,
            stt_lang: None,
            transcription_model: String::new(),
            diarization_model: String::new(),
            auto_name: false,
            terms: Vec::new(),
            lang: "en".into(),
        };
        s.enqueue_job("j1", "r1", "transcribe", &p).unwrap();
        s.set_job_done("j1").unwrap();
        s.enqueue_job("j2", "r1", TRANSLATE_JOB_KIND, &p).unwrap();
        s.set_job_failed("j2", "error.job.boom").unwrap();
        let rows = s.list_recording_rows().unwrap();
        let latest = rows[0].latest_job.as_ref().unwrap();
        assert_eq!(
            (latest.kind.as_str(), latest.status.as_str()),
            ("transcribe", "done")
        );
    }
}
