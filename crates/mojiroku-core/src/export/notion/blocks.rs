//! Render meeting details as Notion blocks.
//!
//! Keep rendering separate from HTTP and API calls.

use super::RICH_TEXT_LIMIT;
use crate::export::common::{parse_bullet, template_label};
use crate::lang::Lang;
use crate::store::RecordingDetail;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Paragraph character limit below Notion's 2,000-character cap.
const PARAGRAPH_CHAR_LIMIT: usize = 1800;

/// Build the minutes page with summaries followed by transcription.
pub(super) fn build_blocks(
    detail: &RecordingDetail,
    lang: Lang,
    template_names: &HashMap<String, String>,
) -> Vec<Value> {
    let mut blocks: Vec<Value> = Vec::new();

    // Render minutes, summaries and action items.
    for s in &detail.summaries {
        let label = template_label(&s.template_id, lang, template_names);
        blocks.push(heading_block(2, label));
        blocks.extend(md_to_blocks(&s.content));
    }

    // Merge adjacent turns by speaker to reduce block counts.
    if !detail.transcript.segments.is_empty() {
        let turns = merged_turns(detail);
        // Add a divider and heading only when at least one turn contains text.
        if turns.iter().any(|(_, text)| !text.is_empty()) {
            blocks.push(divider_block());
            blocks.push(heading_block(
                2,
                match lang {
                    Lang::Ja => "文字起こし",
                    Lang::En => "Transcript",
                },
            ));
            for (speaker_id, text) in turns {
                if text.is_empty() {
                    continue; // Skip empty turns
                }
                // Resolve names at render time. Merge by speaker ID.
                let line = match speaker_id {
                    Some(id) => format!("{}: {}", speaker_display(id, &detail.speakers), text),
                    None => text,
                };
                push_paragraphs(&mut blocks, &line);
            }
        }
    }

    if blocks.is_empty() {
        blocks.push(paragraph_block(match lang {
            Lang::Ja => "（内容なし）",
            Lang::En => "(empty)",
        }));
    }
    blocks
}

/// Split long lines at the paragraph character limit.
fn push_paragraphs(blocks: &mut Vec<Value>, line: &str) {
    let chars: Vec<char> = line.chars().collect();
    for chunk in chars.chunks(PARAGRAPH_CHAR_LIMIT) {
        let s: String = chunk.iter().collect();
        blocks.push(paragraph_block(&s));
    }
}

/// Merge consecutive segments by speaker ID so different people with the same display name stay
/// separate. Resolve names later in build_blocks.
fn merged_turns(detail: &RecordingDetail) -> Vec<(Option<&str>, String)> {
    let mut turns: Vec<(Option<&str>, String)> = Vec::new();
    for seg in &detail.transcript.segments {
        let who = seg.speaker_id.as_deref();
        let text = seg.text.trim();
        match turns.last_mut() {
            Some((prev, buf)) if *prev == who => {
                if !text.is_empty() {
                    if !buf.is_empty() {
                        buf.push(' ');
                    }
                    buf.push_str(text);
                }
            }
            _ => turns.push((who, text.to_string())),
        }
    }
    turns
}

/// Prefer display names over saved labels.
fn speaker_display(id: &str, speakers: &[crate::schemas::Speaker]) -> String {
    speakers
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.display_name.clone().unwrap_or_else(|| s.label.clone()))
        .unwrap_or_else(|| id.to_string())
}

/// Convert summary Markdown to Notion blocks.
fn md_to_blocks(md: &str) -> Vec<Value> {
    let mut blocks = Vec::new();
    for raw in md.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some((level, rest)) = parse_heading(line) {
            blocks.push(heading_block(level, &strip_inline(rest)));
        } else if let Some(rest) = parse_bullet(line) {
            blocks.push(bullet_block(&strip_inline(rest)));
        } else {
            blocks.push(paragraph_block(&strip_inline(line)));
        }
    }
    blocks
}

/// Extract heading level and text.
fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if hashes == 0 {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    Some((hashes.min(3) as u8, rest.trim()))
}

/// Strip inline Markdown formatting.
fn strip_inline(s: &str) -> String {
    s.replace("**", "").replace("__", "").replace('`', "")
}

fn heading_block(level: u8, text: &str) -> Value {
    let key = match level {
        1 => "heading_1",
        2 => "heading_2",
        _ => "heading_3",
    };
    json!({ "object": "block", "type": key, key: { "rich_text": rich_text(text) } })
}

fn paragraph_block(text: &str) -> Value {
    json!({ "object": "block", "type": "paragraph", "paragraph": { "rich_text": rich_text(text) } })
}

fn bullet_block(text: &str) -> Value {
    json!({ "object": "block", "type": "bulleted_list_item", "bulleted_list_item": { "rich_text": rich_text(text) } })
}

fn divider_block() -> Value {
    json!({ "object": "block", "type": "divider", "divider": {} })
}

/// Build a Notion rich_text array.
fn rich_text(text: &str) -> Vec<Value> {
    if text.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    chars
        .chunks(RICH_TEXT_LIMIT)
        .map(|chunk| {
            let content: String = chunk.iter().collect();
            json!({ "type": "text", "text": { "content": content } })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::{Recording, Segment, SourceType, Speaker, Summary, Transcript};

    #[test]
    fn md_maps_headings_bullets_paragraph() {
        let blocks = md_to_blocks("# 見出し\n\n- 箇条\n本文\n#### 深い見出し");
        assert_eq!(blocks.len(), 4); // Skip blank lines
        assert_eq!(blocks[0]["type"], "heading_1");
        assert_eq!(blocks[1]["type"], "bulleted_list_item");
        assert_eq!(blocks[2]["type"], "paragraph");
        assert_eq!(blocks[3]["type"], "heading_3"); // Cap deeper headings at heading_3
    }

    #[test]
    fn strip_inline_removes_bold_markers() {
        assert_eq!(strip_inline("**重要**な`点`"), "重要な点");
    }

    /// Keep inner hashes in Notion headings even though Slack strips them. Preserve this
    /// distinction in shared helpers.
    #[test]
    fn heading_keeps_inner_hash_unlike_slack() {
        assert_eq!(parse_heading("## # 議題"), Some((2, "# 議題")));
        let blocks = md_to_blocks("## # 議題");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0]["type"], "heading_2");
        assert_eq!(
            blocks[0]["heading_2"]["rich_text"][0]["text"]["content"],
            "# 議題"
        );
        // Require whitespace after heading markers to preserve hashtags.
        assert_eq!(parse_heading("#tag です"), None);
    }

    #[test]
    fn rich_text_chunks_over_limit() {
        let long = "あ".repeat(2500);
        assert_eq!(rich_text(&long).len(), 2); // 2000 + 500
        assert!(rich_text("").is_empty());
    }

    #[test]
    fn merged_turns_collapses_consecutive_same_speaker() {
        let detail = RecordingDetail {
            recording: Recording {
                id: "r1".into(),
                source_type: SourceType::File,
                title: Some("t".into()),
                duration_ms: 1000,
                sample_rate: 16000,
                created_at: "2026-06-27T00:00:00Z".into(),
            },
            transcript: Transcript {
                language: None,
                segments: vec![
                    seg("あ", Some("s1")),
                    seg("い", Some("s1")),
                    seg("う", Some("s2")),
                ],
            },
            summaries: vec![Summary {
                template_id: "minutes".into(),
                content: "# 見出し\n本文".into(),
                action_items: vec![],
                stale: false,
            }],
            speakers: vec![
                Speaker {
                    id: "s1".into(),
                    label: "話者1".into(),
                    display_name: Some("田中".into()),
                },
                Speaker {
                    id: "s2".into(),
                    label: "話者2".into(),
                    display_name: None,
                },
            ],
            active_job: None,
        };
        // Merge by speaker ID even when names match.
        let turns = merged_turns(&detail);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0], (Some("s1"), "あ い".to_string()));
        assert_eq!(turns[1], (Some("s2"), "う".to_string()));

        // Check summary heading and body blocks,
        //              then a divider, transcript heading and two turns.
        let blocks = build_blocks(&detail, Lang::Ja, &HashMap::new());
        assert_eq!(blocks.len(), 7);
        assert_eq!(blocks[0]["type"], "heading_2"); // Minutes
        assert_eq!(
            blocks[0]["heading_2"]["rich_text"][0]["text"]["content"],
            "議事録"
        );
        assert_eq!(
            blocks[4]["heading_2"]["rich_text"][0]["text"]["content"],
            "文字起こし"
        );
        assert_eq!(blocks[1]["type"], "heading_1"); // Heading from Markdown
                                                    // Resolve s1 to Tanaka when rendering.
        assert_eq!(
            blocks[6]["paragraph"]["rich_text"][0]["text"]["content"],
            "話者2: う"
        );
        assert_eq!(
            blocks[5]["paragraph"]["rich_text"][0]["text"]["content"],
            "田中: あ い"
        );
    }

    /// Different speaker IDs can share a display name (Issue #5).
    #[test]
    fn different_speakers_same_display_name_stay_separate() {
        let speakers = vec![
            Speaker {
                id: "s1".into(),
                label: "話者1".into(),
                display_name: Some("田中".into()),
            },
            Speaker {
                id: "s2".into(),
                label: "話者2".into(),
                display_name: Some("田中".into()),
            },
        ];
        let detail = detail_with(
            vec![seg("あ", Some("s1")), seg("い", Some("s2"))],
            speakers,
            vec![],
        );
        let turns = merged_turns(&detail);
        assert_eq!(turns.len(), 2); // Separate turns by speaker ID
                                    // Expect two paragraphs despite equal names.
        let blocks = build_blocks(&detail, Lang::Ja, &HashMap::new());
        let paras: Vec<_> = blocks.iter().filter(|b| b["type"] == "paragraph").collect();
        assert_eq!(paras.len(), 2);
    }

    /// English headings and defaults match frontend labels.
    #[test]
    fn build_blocks_english_headings_and_fallbacks() {
        let detail = detail_with(
            vec![seg("hello", None)],
            vec![],
            vec![Summary {
                template_id: "minutes".into(),
                content: "body".into(),
                action_items: vec![],
                stale: false,
            }],
        );
        let blocks = build_blocks(&detail, Lang::En, &HashMap::new());
        assert_eq!(
            blocks[0]["heading_2"]["rich_text"][0]["text"]["content"],
            "Minutes"
        );
        assert_eq!(
            blocks[3]["heading_2"]["rich_text"][0]["text"]["content"],
            "Transcript"
        );

        // Empty input gets a single placeholder paragraph.
        let empty = build_blocks(
            &detail_with(vec![], vec![], vec![]),
            Lang::En,
            &HashMap::new(),
        );
        assert_eq!(empty.len(), 1);
        assert_eq!(
            empty[0]["paragraph"]["rich_text"][0]["text"]["content"],
            "(empty)"
        );
    }

    /// Use the latest custom template name as its heading.
    #[test]
    fn build_blocks_custom_template_heading() {
        let summary = Summary {
            template_id: "custom:a".into(),
            content: "body".into(),
            action_items: vec![],
            stale: false,
        };
        let detail = detail_with(vec![], vec![], vec![summary]);
        let names = HashMap::from([("custom:a".to_string(), "1on1 <メモ>".to_string())]);
        let blocks = build_blocks(&detail, Lang::En, &names);
        let heading = &blocks[0]["heading_2"]["rich_text"][0]["text"]["content"];
        assert_eq!(heading, "1on1 <メモ>");
    }

    /// Empty transcript segments produce no paragraphs (Issue #6).
    #[test]
    fn empty_text_segments_produce_no_blocks() {
        let detail = detail_with(
            vec![seg("   ", Some("s1")), seg("", None)],
            vec![Speaker {
                id: "s1".into(),
                label: "話者1".into(),
                display_name: None,
            }],
            vec![],
        );
        let blocks = build_blocks(&detail, Lang::Ja, &HashMap::new());
        // Without summaries, emit just the empty placeholder.
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            blocks[0]["paragraph"]["rich_text"][0]["text"]["content"],
            "（内容なし）"
        );
    }

    /// Split even one long turn at the paragraph limit (Issue #4).
    #[test]
    fn long_turn_splits_into_multiple_paragraphs() {
        let long = "あ".repeat(PARAGRAPH_CHAR_LIMIT * 2 + 10); // No speaker means one turn
        let detail = detail_with(vec![seg(&long, None)], vec![], vec![]);
        let blocks = build_blocks(&detail, Lang::Ja, &HashMap::new());
        let paras: Vec<_> = blocks.iter().filter(|b| b["type"] == "paragraph").collect();
        assert_eq!(paras.len(), 3); // 1800 + 1800 + 10
                                    // Keep a single rich_text element per paragraph.
        for p in paras {
            assert_eq!(p["paragraph"]["rich_text"].as_array().unwrap().len(), 1);
        }
    }

    fn detail_with(
        segments: Vec<Segment>,
        speakers: Vec<Speaker>,
        summaries: Vec<Summary>,
    ) -> RecordingDetail {
        RecordingDetail {
            recording: Recording {
                id: "r1".into(),
                source_type: SourceType::File,
                title: Some("t".into()),
                duration_ms: 1000,
                sample_rate: 16000,
                created_at: "2026-06-27T00:00:00Z".into(),
            },
            transcript: Transcript {
                language: None,
                segments,
            },
            summaries,
            speakers,
            active_job: None,
        }
    }

    fn seg(text: &str, speaker: Option<&str>) -> Segment {
        Segment {
            idx: 0,
            start_ms: 0,
            end_ms: 0,
            text: text.into(),
            speaker_id: speaker.map(|s| s.into()),
        }
    }
}
