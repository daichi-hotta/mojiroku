# 0025. Expose remote MCP through an OAuth 2.1 gateway and Cloudflare Tunnel

- Status: Accepted, verified end to end from claude.ai on 2026-07-18
- Date: 2026-07-13

See [ADR-0010](./ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md) for local MCP, [ADR-0011](./ADR-0011_配布は未署名dmgでCloudflareとReleases.md) for Cloudflare hosting and [ADR-0019](./ADR-0019_連携のOAuthワンクリック化.md) for Worker OAuth.

## Context

Claude Desktop and Claude Code can launch the stdio server on the Mac. Web and mobile
claude.ai connectors need an HTTP endpoint with OAuth 2.1. The goal is to let a single
owner read their local minutes remotely while keeping hosting free. No multi-user
identity system is needed.

## Decision

Extend the same three read-only tools to Streamable HTTP. The gateway forwards only
authorized requests.

```
claude.ai custom connector
  │  OAuth 2.1 (DCR and S256 PKCE) plus access token
  ▼
mcp.mojiroku.com (Cloudflare Worker, workers/mcp-gateway/)
  │  Validate token and replace it with ORIGIN_TOKEN
  ▼
<origin-host> (Cloudflare Tunnel via cloudflared)
  │  Forward to 127.0.0.1:8970
  ▼
mojiroku-mcp --http 8970 (local bearer check and read-only database)
```

### 1. Optional HTTP server

With `--http <port>`, use rmcp's `transport-streamable-http-server` and axum at
`127.0.0.1:<port>/mcp`. Bind only to loopback. Existing no-argument registrations
keep stdio. Reject unknown arguments so typos cannot leave launchd waiting on a
stdio process.

- Read `MOJIROKU_MCP_TOKEN` from the environment to keep it out of process arguments.
  Refuse startup below 32 characters. Compare in constant time and return the same
  401 for all authentication failures.
- rmcp validates Host against DNS rebinding. It allows loopback by default.
  Add `--allowed-host <origin-host>` for the Tunnel Host header.

### 2. OAuth gateway in `workers/mcp-gateway/`

Use `@cloudflare/workers-oauth-provider` for `/authorize`, `/token`, `/register`
(DCR) and `/.well-known/*`. The library stores token hashes in `OAUTH_KV`.
Only verified `/mcp` requests reach `apiHandler`. Require S256 with
`allowPlainPKCE: false`.

- At consent compare `GATEWAY_PASSPHRASE` in constant time. A one-second delay
  per failure cannot limit parallel attempts. One `AuthorizeGuard` Durable Object
  reserves each POST attempt before comparison. At ten attempts in one hour return
  429 even for the correct phrase until the window ends. Reset after success.
  Accept possible lockout because approval occurs about once per 30 days.
- DCR is public. Limit `redirect_uris` in `clientRegistrationCallback` to
  `https://claude.ai/api/mcp/auth_callback` and the announced migration target
  `https://claude.com/api/mcp/auth_callback`. Check again at `/authorize` for older
  clients. Otherwise a malicious registration could divert an approved code.
  Show the destination host and HTML-escape the externally supplied client name.
- Prevent framing with `frame-ancestors 'none'` and `X-Frame-Options: DENY`.
  Omit `form-action` because it can also block the 302 to claude.ai.
- Replace `Authorization` with the bearer `ORIGIN_TOKEN` matching the local
  `MOJIROKU_MCP_TOKEN`. Drop `cookie`. Return the response unchanged for SSE and
  `Mcp-Session-Id`. The client sees only revocable OAuth credentials. If those
  leak, revoke them at the gateway without exposing the fixed local token.
- Use `wrangler secret put` for `GATEWAY_PASSPHRASE`, `ORIGIN_TOKEN` and optional
  `CF_ACCESS_CLIENT_ID` and `CF_ACCESS_CLIENT_SECRET`. Keep only key names in
  `wrangler.jsonc`, `package.json` and `index.ts`.

### 3. Tunnel

Route `<origin-host>` through `cloudflared` to `127.0.0.1:8970` without opening a
port or obtaining a fixed IP. The Mac still checks its bearer. Since public DNS
exposes the hostname, a Cloudflare Access service-token-only policy can restrict
the Tunnel to the gateway. Forward `CF-Access-Client-Id` and `CF-Access-Client-Secret`
only when both settings exist. Configure Access separately in the dashboard.

### 4. Local services

Run `mojiroku-mcp --http 8970 --allowed-host <origin-host>` through launchd with
`RunAtLoad` and `MOJIROKU_MCP_TOKEN` in plist `EnvironmentVariables`. Keep
`cloudflared` running the same way. WAL supports concurrent reads even with the
desktop app closed.

## Deployment and verification

Deploy separately with `cd workers/mcp-gateway && npx wrangler deploy`. The
[ADR-0020](./ADR-0020_自動リリースパイプライン.md) pipeline handles app releases only. Commit gateway source and ignore
`node_modules` and `.wrangler`. Keep personal launchd plists, cloudflared settings,
secrets and setup notes outside the repository.

Live checks returned 201 for DCR, the consent form for a registered client,
401 for unauthenticated `/mcp` and 200 for `/.well-known/oauth-authorization-server`.
Both launchd services logged normal startup. On 2026-07-18 a claude.ai connector
at `https://mcp.mojiroku.com/mcp` registered, completed consent and returned real
Mac database results from `list_recent_meetings` through the entire chain.

## Consequences

Internet access expands exposure. The Tunnel, OAuth and passphrase, local bearer
and read-only database provide separate protections for one owner. Remote access
requires an awake Mac and both services. Keep stdio unchanged. As in [ADR-0024](./ADR-0024_バックグラウンドジョブ基盤.md),
`open_readonly` requires rebuilding MCP against v5 core when the app moves to v5.
