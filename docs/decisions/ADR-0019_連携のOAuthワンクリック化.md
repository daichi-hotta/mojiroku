# 0019. Connect Slack, Google and Notion via OAuth with loopback and a free Worker

- Status: Accepted
- Date: 2026-06-29

This changes authentication and retrieval in [ADR-0013](./ADR-0013_Notion書き出し.md), [ADR-0014](./ADR-0014_Slack送信.md) and [ADR-0016](./ADR-0016_カレンダー取り込み.md). The exporters,
formatting, blocks and iCal parser still apply.

## Context

Phase 6 beta users struggled to create an internal Notion integration, share a page
and paste its ID and token, create and paste a Slack webhook or find the secret
Google Calendar iCal URL. We previously avoided OAuth for cost and review reasons.
Provider documentation and tests changed those assumptions.

A one-shot listener on `http://127.0.0.1:{port}` works like gcloud or gh and
needs no persistent server. Slack rejects `incoming-webhook` and other bot scopes
with “Bot scopes are not allowed when redirecting to a non-web URI.” Posting as
a bot requires an HTTPS callback. Google Desktop supports PKCE and loopback.
Notion REST needs a confidential client secret and lacks PKCE.

## Decision

Users click Connect and approve in a browser. Share `src-tauri/src/oauth.rs` with
provider-specific endpoints, scopes and callbacks. Support fixed and ephemeral
loopback ports. Use UUID v4 randomness for state and the PKCE verifier, derive the
S256 challenge and test against RFC 7636 vectors. Run blocking ureq token exchanges
in `spawn_blocking`.

### Slack

Extend the `mojiroku.com` Cloudflare Worker ([ADR-0011](./ADR-0011_配布は未署名dmgでCloudflareとReleases.md)) with `/oauth/slack/{start,callback}`.
Keep both client ID and secret in Worker secrets. Handle consent and exchange there
and return the incoming webhook URL to loopback via HTTP 302. Save it under
`slack_webhook_url`. The desktop app requires no Slack credentials or PKCE for this
flow and `slack.rs` keeps its exporter and mrkdwn conversion. Enable Public Distribution
for separate workspaces. User scopes would post under a personal name and require
channel selection in the app.

### Google

Use direct desktop PKCE with loopback. Google treats desktop client IDs and secrets
as public, so include them in `oauth.rs`. Request `access_type=offline` and
`prompt=consent`. Keep `google_oauth_access`, `google_oauth_refresh` and
`google_token_expiry` in Keychain. Refresh 60 seconds early. Use Calendar
`events.list` with `singleEvents=true&orderBy=startTime` for server-side recurrence
expansion. Exclude all-day events. Keep private iCal for users without OAuth.

### Notion

Use Worker routes `/oauth/notion/{start,callback}` and `owner=user`. Exchange using
Basic auth (`client_id:secret`), JSON and `Notion-Version`. Redirect the access token
via 302 to loopback and save in `notion_token`. Older internal tokens remain usable.
Keep `NotionExporter`, the page parent, blocks and pinned API. List authorized pages
with `export::accessible_pages` via search. Show a dropdown or pick the sole result.

Remote MCP at `mcp.notion.com` offered OAuth 2.1, dynamic client registration and
PKCE without a server, secret or registration. Slack already requires a Worker.
REST reuses the tested 509-line exporter and avoids adding rmcp and reqwest. The
rmcp client lacked a public bearer injection API and would take over OAuth.
REST defaults to non-expiring tokens. Leave **token expiration off**. Hourly expiry
and rotating refresh tokens apply to MCP or opt-in expiry. Enabling expiry would
require a Worker refresh route. The Worker stays out of ordinary exports.

### Shared broker rules

Register only the HTTPS Worker callbacks with providers. Carry the port in `state`
and match the Worker allowlist `BROKER_REDIRECT_PORTS = [8765,8766,8767]` to prevent
open redirects. Save returned credentials in Keychain. Slack and Notion credentials
travel in local redirect URLs and may remain in browser history, an accepted beta risk.

## Consequences and risks

The free Worker runs only when connecting. Google communicates directly with each
device. Daichi maintains three apps, Slack distribution, Google's consent screen and
a public Notion integration. Calendar's sensitive scope triggers an unverified-app
warning and 100-user cap. Accept this for a beta below 100 and verify later. Keep
`SLACK_CLIENT_ID`, `SLACK_CLIENT_SECRET`, `NOTION_CLIENT_ID` and `NOTION_CLIENT_SECRET`
in Worker secrets.

Hardware tests found two bugs. On macOS accepted sockets inherit nonblocking mode,
unlike Linux. Call `set_nonblocking(false)` after accept. `wait_for_redirect` must
recognize `webhook` and `notion` alongside `code` to avoid hanging on a blank page.
**2026-10-22**. Check `state` inside the listener, including for errors. Serve a
neutral page on mismatch and wait until `REDIRECT_TIMEOUT`. Worker `bounce` and
Google error responses include state, so user denial still finishes promptly.

Hardware E2E passed for a Slack post, Google event list and Notion minutes on the
selected page. At the time production used `cd landing && npx wrangler deploy`.
Workers Builds tracked `develop`, so failures before the feature merged did not
overwrite production.

See [ADR-0012](./ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md), `landing/worker/index.ts` and the Phase 6 [roadmap](../product/roadmap.md).
