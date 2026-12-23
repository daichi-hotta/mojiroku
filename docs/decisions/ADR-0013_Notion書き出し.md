# 0013. Export minutes to a Notion child page using a core exporter and internal token

- Status: Accepted. [ADR-0019](./ADR-0019_連携のOAuthワンクリック化.md) replaces authentication with OAuth and keeps the exporter, page parent and block construction.
- Date: 2026-06-27

## Context

For the first Phase 6 integration, build on [ADR-0012](./ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md) and spec §8. An internal integration
token avoids a hosted OAuth callback and keeps costs at $0. Database parents require
title property discovery and newer APIs require `data_source_id` in place of
`database_id`. A page parent always uses `title`. Even locally generated minutes and
their transcripts leave the device on export.

Notion's API reference confirmed bearer authorization, a `Notion-Version` header
and up to 100 children per create or append. The current version was 2026-03-11.
Page parents, paragraph, heading and bulleted list blocks and response `url` have
been stable since 2021. Each rich text element allows 2,000 characters before a 400
validation error. Arrays also have limits.

## Decision

1. Users create a token at `notion.so/my-integrations`, share the target page with the
   integration and paste the token and parent URL or ID. Use Keychain account
   `notion_token` via `set_secret`, `has_secret` and `delete_secret`. Only Rust reads
   it. Store `notion_parent_id` in `settings.json` with `serde(default)`.
2. Put blocking ureq calls in `crates/mojiroku-core/src/export/notion.rs` like
   `byok.rs`. Set a 60 s overall timeout. `notion_err` distinguishes 401, 403, 404
   and 400 and surfaces the body. Test Markdown conversion, ID normalization and
   speaker merging as pure functions.
3. Pin `Notion-Version` to `2022-06-28`. Call `POST /v1/pages` with
   `parent {type:"page_id", page_id}`, `properties.title` and the first 100 children.
   Send the rest in batches of 100 via `PATCH /v1/blocks/{block_id}/children`,
   which returns created blocks. Preserve every block.
4. Include minutes, summaries and actions, then a divider and transcript. Merge
   consecutive turns by `speaker_id` so matching display names stay distinct.
   Resolve names at render time. Skip empty turns and split paragraphs at 1,800
   characters to bound long undiarized text and rich text arrays. Strip simple
   inline markers (double asterisks, double underscores and backticks) and disclose
   this limitation.
5. Explain that both summaries and transcripts go to Notion in Settings → Integrations,
   below the SharePopover button, in its footer and in the privacy panel. Show this
   separately from BYOK regardless of engine. Only send on an explicit click.
   Guard `doNotion` with `useRef` to prevent duplicate pages.

## Consequences and risks

Unit tests cover block construction. Verify token creation, sharing and delivery with
a real integration before release. Users can distinguish token failures (401), missing
sharing (404) and malformed IDs (400). Review across five areas found six issues,
all fixed above (privacy disclosure, duplicate sends, timeout, long paragraphs,
same-name speakers and empty turns).

Adding database rows later requires an API upgrade, data source support and title
property detection. Full inline Markdown conversion remains open. PDF, Slack and
calendar integrations follow separately.
