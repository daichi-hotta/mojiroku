//! Export to external services only at the user's request.
//!
//! Send summaries and transcripts to Notion, or summaries only to Slack. Keep integration tokens
//! and webhook URLs in Keychain through src-tauri's secrets module. `docx` packs a local Word file.

mod common;
pub mod docx;
pub mod notion;
pub mod slack;

pub use notion::{accessible_pages as notion_accessible_pages, NotionExporter, NotionPage};
pub use slack::SlackExporter;
