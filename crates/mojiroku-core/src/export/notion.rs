//! Export minutes through a Notion integration.
//!
//! Sending transfers both summaries and transcript to Notion.
//!
//! This module handles Notion HTTP requests, including
//!   page exports and destination discovery.
//! The blocks submodule renders meeting content.
//!
//! Use stable API version 2022-06-28.

use super::common::{cap_chars, meeting_title};
use crate::error::{CoreError, Result};
use crate::lang::Lang;
use crate::store::RecordingDetail;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Render minutes as Notion block JSON.
mod blocks;
use blocks::build_blocks;

/// Pin a stable version supporting parent pages and basic blocks.
const NOTION_VERSION: &str = "2022-06-28";
const API_PAGES: &str = "https://api.notion.com/v1/pages";
/// Limit children per page creation or append request.
const MAX_CHILDREN: usize = 100;
/// Notion limits each rich_text element to 2,000 characters.
const RICH_TEXT_LIMIT: usize = 2000;
/// Total timeout in seconds for Notion API calls.
const HTTP_TIMEOUT_SECS: u64 = 60;

/// Create Notion pages with a user-supplied token.
pub struct NotionExporter {
    /// Internal integration token.
    pub token: String,
    /// Parent page ID or Notion page URL.
    pub parent_id: String,
    /// Use the app language at export time for headings and defaults.
    pub lang: Lang,
    /// Map custom template IDs to current heading names.
    pub template_names: HashMap<String, String>,
}

impl NotionExporter {
    /// Create minutes under the parent page and return the resulting Notion URL.
    pub fn export(&self, detail: &RecordingDetail) -> Result<String> {
        let parent = normalize_page_id(&self.parent_id)?;
        let title = meeting_title(detail.recording.title.as_deref(), self.lang);
        let blocks = build_blocks(detail, self.lang, &self.template_names);

        // Bound reads so stalled responses cannot tie up threads.
        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(HTTP_TIMEOUT_SECS))
            .build();

        // 1. Create the page with up to 100 blocks.
        let head_len = blocks.len().min(MAX_CHILDREN);
        let body = json!({
            "parent": { "type": "page_id", "page_id": parent },
            "properties": {
                "title": { "title": [ { "type": "text", "text": { "content": cap_chars(title, RICH_TEXT_LIMIT) } } ] }
            },
            "children": &blocks[..head_len],
        });
        let resp = agent
            .post(API_PAGES)
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Notion-Version", NOTION_VERSION)
            .send_json(body)
            .map_err(|e| notion_err("notion ページ作成", e))?;
        let v: Value = resp
            .into_json()
            .map_err(|e| CoreError::Model(format!("notion json: {e}")))?;
        let page_id = v["id"]
            .as_str()
            .ok_or_else(|| CoreError::Model("notion: 応答に id がありません".to_string()))?
            .to_string();
        let url = v["url"].as_str().unwrap_or_default().to_string();

        // 2. Append all remaining blocks in groups of 100.
        for chunk in blocks[head_len..].chunks(MAX_CHILDREN) {
            self.append(&agent, &page_id, chunk)?;
        }
        Ok(url)
    }

    /// Append up to 100 blocks to an existing page.
    fn append(&self, agent: &ureq::Agent, page_id: &str, children: &[Value]) -> Result<()> {
        let url = format!("https://api.notion.com/v1/blocks/{page_id}/children");
        agent
            .patch(&url)
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Notion-Version", NOTION_VERSION)
            .send_json(json!({ "children": children }))
            .map_err(|e| notion_err("notion 追記", e))?;
        Ok(())
    }
}

/// Pages visible to the integration as export destinations.
#[derive(serde::Serialize)]
pub struct NotionPage {
    pub id: String,
    pub title: String,
}

/// Search for export destinations.
const API_SEARCH: &str = "https://api.notion.com/v1/search";

/// List pages accessible with the integration token.
pub fn accessible_pages(token: &str) -> Result<Vec<NotionPage>> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build();
    let resp = agent
        .post(API_SEARCH)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Notion-Version", NOTION_VERSION)
        .send_json(json!({
            "filter": { "value": "page", "property": "object" },
            "page_size": 100
        }))
        .map_err(|e| notion_err("notion ページ検索", e))?;
    let v: Value = resp
        .into_json()
        .map_err(|e| CoreError::Model(format!("notion json: {e}")))?;
    let mut pages = Vec::new();
    for r in v["results"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        if r["object"].as_str() != Some("page") {
            continue;
        }
        let Some(id) = r["id"].as_str() else { continue };
        let title = page_title(r).unwrap_or_else(|| "(無題)".to_string());
        pages.push(NotionPage {
            id: id.to_string(),
            title,
        });
    }
    Ok(pages)
}

/// Extract the title from page properties.
fn page_title(page: &Value) -> Option<String> {
    let props = page["properties"].as_object()?;
    for prop in props.values() {
        if prop["type"].as_str() == Some("title") {
            let text: String = prop["title"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| t["plain_text"].as_str())
                .collect();
            let t = text.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

/// Map Notion errors to stable error.export.* keys.
fn notion_err(label: &str, e: ureq::Error) -> CoreError {
    match e {
        ureq::Error::Status(code, resp) => {
            let body: String = resp
                .into_string()
                .unwrap_or_default()
                .chars()
                .take(400)
                .collect();
            let key = match code {
                401 => "error.export.notion_unauthorized",
                403 | 404 => "error.export.notion_page_access",
                _ => "error.export.notion_api",
            };
            CoreError::Model(format!("{key}: {label} {code}: {body}"))
        }
        other => CoreError::Model(format!("error.export.notion_api: {label}: {other}")),
    }
}

/// Parse a pasted Notion page URL or raw ID.
fn normalize_page_id(input: &str) -> Result<String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(CoreError::Model(
            "error.export.notion_parent_missing".to_string(),
        ));
    }
    // Remove query and fragment first because view IDs can also be 32 hex digits.
    let path = s.split(['?', '#']).next().unwrap_or(s);
    let hex: String = path.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() < 32 {
        return Err(CoreError::Model(format!(
            "Notion ページ ID を認識できません（32 桁 ID か共有ページの URL を貼ってください）: {input}"
        )));
    }
    let id = hex[hex.len() - 32..].to_ascii_lowercase();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &id[0..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..32]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_accepts_raw_dashed_and_url() {
        let id = "1f2e3d4c5b6a7980a1b2c3d4e5f6a7b8";
        let dashed = "1f2e3d4c-5b6a-7980-a1b2-c3d4e5f6a7b8";
        assert_eq!(normalize_page_id(id).unwrap(), dashed);
        assert_eq!(normalize_page_id(dashed).unwrap(), dashed);
        // Handle hex-like title words such as Cafe before the trailing ID.
        let url = format!(
            "https://www.notion.so/My-Cafe-Notes-{id}?v=00000000000000000000000000000000&pvs=4"
        );
        assert_eq!(normalize_page_id(&url).unwrap(), dashed);
    }

    #[test]
    fn normalize_rejects_short_and_empty() {
        assert!(normalize_page_id("abc").is_err());
        assert!(normalize_page_id("   ").is_err());
    }
}
