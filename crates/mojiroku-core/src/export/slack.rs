//! Post summaries through Slack incoming webhooks.
//!
//! Sending exports summary data to Slack servers.
//!
//! Slack accepts text and blocks. Success is HTTP 200 with body "ok". Errors include no_service,
//! channel_not_found and invalid_payload.

use super::common::{cap_chars, meeting_title, parse_bullet, template_label};
use crate::error::{CoreError, Result};
use crate::lang::Lang;
use crate::store::RecordingDetail;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Required incoming webhook URL prefix.
const WEBHOOK_PREFIX: &str = "https://hooks.slack.com/services/";
/// Slack allows 50 blocks per message.
const MAX_BLOCKS: usize = 50;
/// Section mrkdwn character limit.
const SECTION_TEXT_LIMIT: usize = 3000;
/// Plain header character limit.
const HEADER_TEXT_LIMIT: usize = 150;
/// Bound the whole HTTP request so a stalled response cannot hold a thread.
const HTTP_TIMEOUT_SECS: u64 = 30;

/// Export summaries through a user-supplied Slack webhook.
pub struct SlackExporter {
    /// Incoming webhook URL from Keychain.
    pub webhook_url: String,
    /// Use the app language at export time for labels and default titles.
    pub lang: Lang,
    /// Map custom template IDs to current names for headings.
    pub template_names: HashMap<String, String>,
}

impl SlackExporter {
    /// Post summaries to Slack. Fail if none exist.
    pub fn export(&self, detail: &RecordingDetail) -> Result<()> {
        let url = validate_webhook(&self.webhook_url)?;
        if detail.summaries.is_empty() {
            return Err(CoreError::Model(
                "error.export.slack_no_summary".to_string(),
            ));
        }
        let title = meeting_title(detail.recording.title.as_deref(), self.lang);
        let blocks = build_blocks(detail, title, self.lang, &self.template_names);
        let fallback = fallback_text(title);

        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(HTTP_TIMEOUT_SECS))
            .build();

        // Split messages beyond 50 blocks to avoid silent truncation.
        for chunk in blocks.chunks(MAX_BLOCKS) {
            let body = json!({ "text": fallback, "blocks": chunk });
            post(&agent, &url, body)?;
        }
        Ok(())
    }
}

/// Require HTTP 200 and body "ok" from the webhook.
fn post(agent: &ureq::Agent, url: &str, body: Value) -> Result<()> {
    let resp = agent.post(url).send_json(body).map_err(slack_err)?;
    let s = resp.into_string().unwrap_or_default();
    if s.trim() != "ok" {
        return Err(CoreError::Model(format!(
            "slack: 想定外の応答: {}",
            s.chars().take(200).collect::<String>()
        )));
    }
    Ok(())
}

/// Validate the Slack webhook URL before use.
fn validate_webhook(raw: &str) -> Result<String> {
    let s = raw.trim();
    if !s.starts_with(WEBHOOK_PREFIX) {
        return Err(CoreError::Model(format!(
            "Slack Webhook URL の形式が不正です（{WEBHOOK_PREFIX}… で始まる必要があります）。設定 → 連携 を確認してください。"
        )));
    }
    Ok(s.to_string())
}

/// Map Slack failures to stable error.export.* keys.
///
/// Never format ureq transport errors directly. In 2.x they include the secret webhook URL,
/// exposing it to JS and toasts. Return only the error kind.
fn slack_err(e: ureq::Error) -> CoreError {
    match e {
        ureq::Error::Status(code, resp) => {
            let body: String = resp
                .into_string()
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect();
            let key = match body.trim() {
                "no_service" | "channel_not_found" => "error.export.slack_webhook_invalid",
                _ => "error.export.slack_api",
            };
            CoreError::Model(format!("{key}: {code} {body}"))
        }
        // Use kind() alone to avoid leaking the URL.
        other => CoreError::Model(format!("error.export.slack_api: {}", other.kind())),
    }
}

/// Fallback text for notifications without block support.
fn fallback_text(title: &str) -> String {
    format!("📝 {}", escape_mrkdwn(title))
}

/// Build Slack blocks from summaries only.
fn build_blocks(
    detail: &RecordingDetail,
    title: &str,
    lang: Lang,
    template_names: &HashMap<String, String>,
) -> Vec<Value> {
    let mut blocks: Vec<Value> = vec![header_block(title)];
    for s in &detail.summaries {
        let label = template_label(&s.template_id, lang, template_names);
        blocks.push(section_block(&format!(
            "*{}*",
            escape_mrkdwn(label).replace('*', "＊")
        )));
        let mrkdwn = md_to_mrkdwn(&s.content);
        for chunk in chunk_chars(&mrkdwn, SECTION_TEXT_LIMIT) {
            if !chunk.trim().is_empty() {
                blocks.push(section_block(&chunk));
            }
        }
    }
    blocks
}

/// Convert model Markdown into Slack mrkdwn.
fn md_to_mrkdwn(md: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in md.lines() {
        let t = raw.trim();
        if t.is_empty() || is_thematic_break(t) {
            // Treat blank lines and horizontal rules as paragraph breaks.
            out.push(String::new());
            continue;
        }
        let line = if let Some(rest) = parse_heading(t) {
            format!("*{}*", inline_mrkdwn(rest))
        } else if let Some(rest) = parse_bullet(t) {
            format!("• {}", inline_mrkdwn(rest))
        } else {
            inline_mrkdwn(t)
        };
        out.push(line);
    }
    out.join("\n")
}

/// Prepare inline text for mrkdwn sections.
fn inline_mrkdwn(s: &str) -> String {
    escape_mrkdwn(s).replace("**", "*").replace("__", "*")
}

/// Escape Slack control characters &, < and >.
fn escape_mrkdwn(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Extract heading text, ignoring heading depth.
fn parse_heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if hashes == 0 {
        return None;
    }
    // Require whitespace after hashes to preserve hashtags.
    if !line[hashes..].starts_with(' ') {
        return None;
    }
    Some(line[hashes..].trim_start_matches(['#', ' ']))
}

/// Recognize horizontal rules of at least three matching markers.
fn is_thematic_break(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3
        && (t.bytes().all(|b| b == b'-')
            || t.bytes().all(|b| b == b'*')
            || t.bytes().all(|b| b == b'_'))
}

fn header_block(title: &str) -> Value {
    json!({
        "type": "header",
        "text": { "type": "plain_text", "text": cap_chars(title, HEADER_TEXT_LIMIT) }
    })
}

fn section_block(text: &str) -> Value {
    json!({ "type": "section", "text": { "type": "mrkdwn", "text": text } })
}

/// Limit by Unicode characters to preserve multibyte text.
fn chunk_chars(s: &str, limit: usize) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    s.chars()
        .collect::<Vec<_>>()
        .chunks(limit)
        .map(|c| c.iter().collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas::{Recording, SourceType, Summary, Transcript};

    #[test]
    fn validate_accepts_hooks_url_rejects_others() {
        let ok = "https://hooks.slack.com/services/T000/B000/xxxxxxxx";
        assert_eq!(validate_webhook(ok).unwrap(), ok);
        assert!(validate_webhook("https://evil.example.com/x").is_err());
        assert!(validate_webhook("http://hooks.slack.com/services/a/b/c").is_err()); // Require HTTPS
        assert!(validate_webhook("   ").is_err());
    }

    #[test]
    fn mrkdwn_converts_bold_heading_bullet() {
        let md = "# 見出し\n- 箇条 **太字**\n本文 __強調__";
        let out = md_to_mrkdwn(md);
        assert_eq!(out, "*見出し*\n• 箇条 *太字*\n本文 *強調*");
    }

    #[test]
    fn mrkdwn_strips_double_marked_heading_and_drops_rules() {
        // Collapse duplicate heading markers into one bold heading.
        let md = "# 議事録\n\n---\n\n## # 議題\n\n本文";
        let out = md_to_mrkdwn(md);
        assert_eq!(out, "*議事録*\n\n\n\n*議題*\n\n本文");
        assert!(is_thematic_break("---"));
        assert!(is_thematic_break("***"));
        assert!(is_thematic_break("___"));
        assert!(!is_thematic_break("--"));
        assert!(!is_thematic_break("**太字**"));
        // Preserve inner hashes such as C#.
        assert_eq!(md_to_mrkdwn("## C# の話"), "*C# の話*");
        // Keep #tag as plain text.
        assert_eq!(md_to_mrkdwn("#tag です"), "#tag です");
    }

    #[test]
    fn mrkdwn_escapes_slack_control_chars() {
        // Escape angle brackets and ampersands to avoid Slack markup.
        assert_eq!(
            md_to_mrkdwn("戻り値: Vec<String>"),
            "戻り値: Vec&lt;String&gt;"
        );
        assert_eq!(md_to_mrkdwn("期日: <未定>"), "期日: &lt;未定&gt;");
        assert_eq!(md_to_mrkdwn("Q&A は来週"), "Q&amp;A は来週");
        // Escape ampersands first to avoid double escaping.
        assert_eq!(md_to_mrkdwn("a < b & c"), "a &lt; b &amp; c");
        // Combine bold conversion with escaping.
        assert_eq!(md_to_mrkdwn("**A** <x>"), "*A* &lt;x&gt;");
    }

    #[test]
    fn fallback_text_escapes_title_without_bold_conversion() {
        // Escape titles in top-level mrkdwn text too.
        assert_eq!(
            fallback_text("定例 <!channel> & 共有"),
            "📝 定例 &lt;!channel&gt; &amp; 共有"
        );
        // Preserve identifiers like __init__ without bold conversion.
        assert_eq!(fallback_text("__init__ の件"), "📝 __init__ の件");
    }

    #[test]
    fn chunk_chars_splits_over_limit() {
        let long = "あ".repeat(SECTION_TEXT_LIMIT + 5);
        assert_eq!(chunk_chars(&long, SECTION_TEXT_LIMIT).len(), 2);
        assert!(chunk_chars("", SECTION_TEXT_LIMIT).is_empty());
    }

    #[test]
    fn build_blocks_header_label_content() {
        let detail = detail_with(vec![Summary {
            template_id: "minutes".into(),
            content: "# 決定事項\n- A".into(),
            action_items: vec![],
            stale: false,
        }]);
        let blocks = build_blocks(&detail, "会議X", Lang::Ja, &HashMap::new());
        // Three blocks for header, minutes heading and body
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0]["type"], "header");
        assert_eq!(blocks[0]["text"]["text"], "会議X");
        assert_eq!(blocks[1]["type"], "section");
        assert_eq!(blocks[1]["text"]["text"], "*議事録*");
        assert_eq!(blocks[2]["text"]["text"], "*決定事項*\n• A");
    }

    /// Use English labels matching frontend templates.
    #[test]
    fn build_blocks_english_label() {
        let detail = detail_with(vec![Summary {
            template_id: "action_items".into(),
            content: "- do it".into(),
            action_items: vec![],
            stale: false,
        }]);
        let blocks = build_blocks(&detail, "Meeting X", Lang::En, &HashMap::new());
        assert_eq!(blocks[1]["text"]["text"], "*Action Items*");
    }

    /// Use current custom template names and escape special characters.
    #[test]
    fn build_blocks_custom_template_label_is_escaped() {
        let detail = detail_with(vec![Summary {
            template_id: "custom:a".into(),
            content: "- do it".into(),
            action_items: vec![],
            stale: false,
        }]);
        let names = HashMap::from([("custom:a".to_string(), "1*1 <!channel> & co".to_string())]);
        let blocks = build_blocks(&detail, "Meeting X", Lang::En, &names);
        assert_eq!(
            blocks[1]["text"]["text"],
            "*1＊1 &lt;!channel&gt; &amp; co*"
        );
    }

    #[test]
    fn export_errors_when_no_summaries() {
        // Reject empty summaries before network access even with a plausible URL.
        let detail = detail_with(vec![]);
        let exp = SlackExporter {
            webhook_url: "https://hooks.slack.com/services/T/B/X".into(),
            lang: Lang::Ja,
            template_names: HashMap::new(),
        };
        assert!(exp.export(&detail).is_err());
    }

    fn detail_with(summaries: Vec<Summary>) -> RecordingDetail {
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
                segments: vec![],
            },
            summaries,
            speakers: vec![],
            active_job: None,
        }
    }
}
