# 0053. Connect Claude on the same Mac in one click, and reach claude.ai through a mojiroku relay

- Status: Accepted (@daichi-hotta chose the relay on 2026-12-21). Part 1 is built in PR #264; part 2 is built in #265.
- Date: 2026-12-21
- Related: [[ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供]] (the stdio server), [[ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開]] (the developer's claude.ai path), Issue #199, Issue #198

## Context

`mojiroku-mcp` ships inside the app (`Contents/MacOS/mojiroku-mcp`), but using it takes manual work:

| Client | Before this ADR |
|---|---|
| Claude Desktop (same Mac) | Edit `claude_desktop_config.json` by hand |
| Claude Code (same Mac) | Run `claude mcp add` with the bundled path |
| claude.ai web and mobile | Works only for the developer: one gateway with one passphrase, forwarding to one Mac through one tunnel (ADR-0025) |

The first two are one Mac talking to itself, so they need no server. The third needs something on
the internet that claude.ai can reach, which is where the $0 running cost and "nothing leaves the
Mac unless you send it" promises are at stake.

## Decision

### 1. Claude Desktop and Claude Code: a "Claude" group in Settings › Integrations

- **Claude Desktop**: a Connect button writes one `mcpServers.mojiroku` entry with the bundled
  binary's absolute path into `~/Library/Application Support/Claude/claude_desktop_config.json`
  (`mojiroku_core::claude_desktop`). Other servers and settings keep their values; extra fields of
  an existing `mojiroku` entry, such as `args: ["--db", …]`, are kept. A file that is not a JSON
  object is never rewritten. The file is written to an owner-only temporary file, given the old
  file's permissions, and renamed (it can hold other servers' API keys). Disconnect removes
  only that entry. The row shows Connected, Not connected, or "points to a different mojiroku-mcp"
  (an entry with another command, such as a developer build), and asks the user to install Claude
  Desktop when its folder does not exist. Changes apply when Claude Desktop restarts. The row says
  that what Claude reads is sent to the user's Claude conversation: the server is local, the model is not.
- **Claude Code**: the row shows `claude mcp add mojiroku <bundled path>` with a Copy button. The app
  does not edit Claude Code's own settings.

**Why not a `.mcpb` desktop extension.** Claude Desktop installs an extension by copying its files
into its own folder. A copy of `mojiroku-mcp` would stop updating with the app, and an old binary
cannot open a database with a newer schema (`open_readonly` refuses it). A config entry that points
at the bundled binary always matches the app.

### 2. claude.ai: a relay run by mojiroku, opt-in per Mac

Options compared:

| | A. Per-user tunnel set up by the app | B. Relay run by mojiroku (chosen) | C. Do not offer it |
|---|---|---|---|
| What it is | The app runs `mojiroku-mcp --http` and a tunnel; each user needs a public URL with OAuth in front | `mcp.mojiroku.com` becomes a multi-user gateway; each Mac that opts in keeps an outbound connection to it, and MCP requests are relayed over it | Claude on the same Mac only (part 1) |
| Running cost | $0 for mojiroku, but each user needs a Cloudflare account, a domain, a Worker and cloudflared | Grows with users (Workers requests, one Durable Object per connected Mac, KV); free tier at first, not $0 at scale | $0 |
| Privacy | Meeting text goes through the user's own Cloudflare account | Meeting text passes through mojiroku's gateway (TLS ends there, because claude.ai must read plain text), so it needs an explicit opt-in and an updated privacy policy | Nothing new is reachable from the internet |
| Security | Every user operates an internet-facing endpoint; one mistake exposes their meetings | One breach could expose every connected user's meetings; needs pairing, per-Mac tokens, revocation and abuse limits | No new surface |
| Effort for users | Too high for the first target users (students, hobbyists) | Turn it on in Settings, add one connector URL in claude.ai, type a code | One click |
| Effort for mojiroku | Setup wizard, bundling cloudflared, support | A relay and pairing to build and run | None |

B is chosen: it is the only option a non-technical user can finish, and it needs no account
system if a Mac itself is the identity. A is ruled out because it moves operations work onto every
user; C leaves claude.ai web and mobile to the developer only.

The shape of B, to be detailed and built in #265:

- **Opt-in on the Mac.** Settings › Integrations › Claude gets a "claude.ai" row that is off by
  default and says that what Claude reads passes through mojiroku's server. Turning it on registers
  the Mac with the relay (a random device ID and secret, kept in the keychain) and opens one
  outbound WebSocket. Nothing listens on the Mac, so no tunnel, port or Cloudflare account is needed.
- **Pairing instead of accounts.** The user adds `https://mcp.mojiroku.com/mcp` as a custom connector.
  The gateway's `/authorize` page asks for a short one-time code that the app shows (valid for
  minutes, single use, rate-limited); the grant is bound to that Mac's device ID. Turning the row off,
  or "Disconnect" in the app, revokes the device and every grant for it.
- **Relay.** The Worker keeps today's OAuth 2.1 checks (claude.ai callbacks only, S256 PKCE). After a
  token is checked, it hands the request to the Durable Object of that device, which forwards it over
  the Mac's WebSocket and streams the answer back. Bodies are never stored or logged. When the Mac is
  offline the gateway returns the named causes from #198 (`tunnel_down` becomes "the Mac is not
  connected").
- **On the Mac,** the same read-only server code answers (`mojiroku-mcp`, ADR-0010), so the three
  tools and their read-only guarantee do not change. Whether the app spawns it in a relay mode or a
  login agent runs it is decided in the build issue (the app does not spawn it today).
- **Cost.** Start inside Cloudflare's free tier with WebSocket hibernation. Whether the feature stays
  free or moves to the planned paid tier (#255) is decided when usage is known.
- **The developer's ADR-0025 setup** (passphrase, tunnel to one Mac) keeps working until the relay
  replaces it, then it is removed.

## Consequences

- `docs/guides/mcp.md` leads with the Settings buttons; the hand-written config stays as the manual path.
- The remote section of `docs/guides/mcp.md` stays documented as the developer's own setup (ADR-0025)
  until the relay replaces it.
- The privacy policy and the app's privacy section must name the relay before it ships.
- The landing page is unchanged: since the 2026-12-19 homepage rewrite it does not feature MCP at
  all, by @daichi-hotta's choice, so the setup is described in the app and in `docs/guides/mcp.md` only.
- The app now writes into another app's settings file, but only after a click, only the `mojiroku`
  entry, and never over a file it cannot parse.
