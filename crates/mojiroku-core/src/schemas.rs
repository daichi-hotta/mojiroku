//! データモデル。話者分離対応（`Segment.speaker_id`）を最初から内包する（`docs/engineering/spec.md` §5）。
//!
//! Phase 1 では `speaker_id` を未割当（`None`）で埋め、Phase 2 の話者分離導入時に実値を付与する。
//! これによりスキーマの retrofit が不要になる。

use serde::{Deserialize, Serialize};

/// 入力ソース種別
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

/// 要約テンプレートの種別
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

/// 録音 / セッション（ルートエンティティ）。履歴・エクスポートはここに紐づく。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recording {
    pub id: String,
    pub source_type: SourceType,
    pub title: Option<String>,
    pub duration_ms: u64,
    pub sample_rate: u32,
    /// RFC3339 形式のタイムスタンプ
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

/// 文字起こし結果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Transcript {
    pub language: Option<String>,
    pub segments: Vec<Segment>,
}

/// セグメント。`speaker_id` を Phase 1 から保持し、話者分離の retrofit を不要にする。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    /// DB 上の並び順。**1 発言を指す識別子**として API 境界に出す
    /// （発言単位の話者訂正がこれで対象を指す。Issue #19）。
    ///
    /// ⚠️ 保存前は意味を持たない。`insert_segments` が `enumerate()` で採番し直すため、
    /// 文字起こし直後などの構築時は 0 のままでよい。読み出し時は配列の添字と一致する
    /// （`ORDER BY idx ASC` かつ採番が連番のため）。
    #[serde(default)]
    pub idx: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub speaker_id: Option<String>,
}

/// 話者
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Speaker {
    pub id: String,
    pub label: String,
    pub display_name: Option<String>,
}

/// 要約 / 議事録（生成された出力）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub template_id: String,
    pub content: String,
    pub action_items: Vec<ActionItem>,
    /// 元の文字起こし/話者が後から更新され、この要約が古くなったか（後付け話者分離で立つ・ADR-0024）。
    /// 生成直後は、作成中に元の発言（本文・話者）が変わっていれば true（`save_summary_for_transcript`
    /// の判定・Issue #309）。読み戻し（`get_recording_detail`）では DB の値が入る。旧クライアント/
    /// 旧データとの互換のため serde default。
    #[serde(default)]
    pub stale: bool,
}

/// アクションアイテム
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionItem {
    pub text: String,
    pub assignee: Option<String>,
    pub due: Option<String>,
    /// Ticked in the detail view (`action_items.done_at` is set, Issue #337).
    #[serde(default)]
    pub done: bool,
}

/// 要約テンプレート
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummaryTemplate {
    pub id: String,
    pub name: String,
    pub kind: TemplateKind,
    pub prompt: String,
}
