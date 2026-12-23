# 0014. Send summaries to Slack through an incoming webhook and a core exporter

- Status: Accepted. [ADR-0019](./ADR-0019_連携のOAuthワンクリック化.md) obtains the webhook URL through OAuth. The exporter and mrkdwn conversion in `slack.rs` still apply.
- Date: 2026-06-27

## Context

The second Phase 6 integration reuses [ADR-0013](./ADR-0013_Notion書き出し.md) and [ADR-0012](./ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md) (spec §8). Slack works best
for a short digest. Posting transcripts would overwhelm the channel. An incoming
webhook fixes the channel at creation and needs only a secret URL. A bot token
and `chat.postMessage` allow channel selection but require OAuth, scopes and token
management. A webhook avoids hosting a callback.

Slack documents POST requests to `https://hooks.slack.com/services/T.../B.../XXX`
with `{text, blocks}`. Success is HTTP 200 with body `"ok"`. Errors include status and
a string. Block Kit allows 50 blocks per message, 3,000 characters per mrkdwn section
and 150 plain-text characters per header.

## Decision

- Users create an app at `api.slack.com/apps`, enable Incoming Webhooks, choose a
  channel and paste the URL. Store it under `slack_webhook_url` in Keychain using
  `set_secret`, `has_secret` and `delete_secret`. Rust alone reads it. No channel
  field in `settings.json` is needed.
- In `crates/mojiroku-core/src/export/slack.rs` use blocking ureq and `slack_err`
  to distinguish `no_service`, `channel_not_found` and `invalid_payload`. Test URL
  checks, formatting and blocks as pure functions. Require the exact prefix
  `https://hooks.slack.com/services/` to prevent sending to another host through
  typos, userinfo or misleading subdomains.
- Send **summaries only**. Prompt users to generate one if missing. Explain this
  even for local summaries in Integrations, below the SharePopover button, in the
  footer and privacy panel. Notion receives summaries and transcripts and strips
  formatting. Slack receives summaries and converts formatting. Only send on click.
  Guard `doSlack` with `useRef` against repeated posts.
- Convert headings to `*bold*` after stripping repeated hash groups like `## # Agenda`.
  Turn `-`, `*` and `+` bullets into `• `, `**bold**` and `__bold__` into `*bold*`,
  and remove `---`, `***` and `___` rules. Escape `&` first, then `<` and `>` so
  Slack preserves types like `Vec<String>` instead of parsing links.
- Use a title header, bold summary labels and sections split at the documented
  limits. Split into multiple messages above 50 blocks without dropping content.

## Consequences and risks

A real webhook delivered beta messages on hardware. We inspected mrkdwn rendering.
Review of formatting, disclosure, limits and validation found four issues.

1. **High**. ureq Transport `Display` exposed the secret URL in JS and toasts.
   Use URL-free `kind()` instead. Notion's fixed endpoint has no such secret.
2. **Medium**. Escape section control characters as described above.
3. **Medium**. `save_summary` inserts every regeneration. Keep the latest per
   `template_id` in `get_recording_detail`, matching DetailView and fixing stale
   summaries for Slack, Notion and MCP.
4. **Low**. A 3,000-character boundary may split bold markup. Text stays intact.

Dynamic or multiple channels need bot authentication. Line-based conversion leaves
links and tables incomplete. PDF and calendar support follow separately.
