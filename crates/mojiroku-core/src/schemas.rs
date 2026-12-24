//! Shared data models with optional speaker assignments.
//!
//! Phase 1 leaves speaker_id unset.

use serde::{Deserialize, Serialize};

/// Input source type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    File,
    Mic,
    Live,
    /// A meeting recorded from the Mac's sound only, without the microphone (Issue #347).
    /// Only the `-system.wav` track exists. An older reader treats `system` as a file.
    System,
}

/// Summary template type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateKind {
    Minutes,
    Summary,
    ActionItems,
    /// A user-written template (`summarize::custom`): transcript lines carry times only
    /// when the instruction asks for `mm:ss`, and no to-dos are parsed from the output.
    Custom,
}

/// Recording or session at the root of history and exports.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recording {
    pub id: String,
    pub source_type: SourceType,
    pub title: Option<String>,
    pub duration_ms: u64,
    pub sample_rate: u32,
    /// RFC 3339 timestamp
    pub created_at: String,
}

/// From `at_ms` on, the recording is transcribed in `language` (`"ja"` or `"en"`, Issue #355).
/// `at_ms` counts from the first sample of the system audio, or of the microphone when the
/// recording has no system audio. The first switch is at 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageSwitch {
    pub at_ms: u64,
    pub language: String,
}

/// Transcription result
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Transcript {
    pub language: Option<String>,
    pub segments: Vec<Segment>,
}

/// Keep a speaker ID slot even before diarization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    /// Expose database order as the segment identifier for individual speaker corrections (Issue
    /// #19).
    ///
    /// Only meaningful after saving. insert_segments numbers rows by position, so new segments may
    /// use zero. Reading by ascending idx restores array order.
    #[serde(default)]
    pub idx: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub speaker_id: Option<String>,
}

/// Speaker
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Speaker {
    pub id: String,
    pub label: String,
    pub display_name: Option<String>,
}

/// Generated summary or minutes
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub template_id: String,
    pub content: String,
    pub action_items: Vec<ActionItem>,
    /// Whether subsequent transcript or speaker edits made this summary stale.
    #[serde(default)]
    pub stale: bool,
}

/// Action item
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionItem {
    pub text: String,
    pub assignee: Option<String>,
    pub due: Option<String>,
    /// Ticked in the detail view (`action_items.done_at` is set, Issue #337).
    #[serde(default)]
    pub done: bool,
}

/// Summary template
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummaryTemplate {
    pub id: String,
    pub name: String,
    pub kind: TemplateKind,
    pub prompt: String,
}
