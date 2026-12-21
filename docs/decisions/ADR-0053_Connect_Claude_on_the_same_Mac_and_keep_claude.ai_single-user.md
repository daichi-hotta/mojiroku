# 0053. Connect Claude on the same Mac in one click, and keep claude.ai access single-user for now

- Status: Proposed (waiting for @daichi-hotta)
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

### 2. claude.ai: do not offer it to other users now

Options compared:

| | A. Per-user tunnel set up by the app | B. Multi-user gateway run by mojiroku | C. Do not offer it (chosen for now) |
|---|---|---|---|
| What it is | The app runs `mojiroku-mcp --http` and a tunnel; each user needs a public URL with OAuth in front | mojiroku.com runs one OAuth gateway with accounts; each Mac keeps an outbound connection to it, and requests are relayed | Claude on the same Mac only (part 1); the ADR-0025 setup stays for the developer |
| Running cost | $0 for mojiroku, but each user needs a Cloudflare account, a domain, a Worker and cloudflared | Grows with users (Workers requests, Durable Objects for the relay, KV); not $0 at scale | $0 |
| Privacy | Meeting text goes through the user's own Cloudflare account | Meeting text goes through mojiroku's servers (TLS ends at the gateway), so "it leaves the Mac only when you send it" needs an explicit opt-in and a new privacy policy | Nothing new is reachable from the internet; as with any connector, what Claude reads goes into the user's Claude conversation |
| Security | Every user operates an internet-facing endpoint; one mistake exposes their meetings | One breach exposes every connected user's meetings; needs accounts, pairing, token revocation and abuse limits | No new surface |
| Effort for users | Too high for the first target users (students, hobbyists) | One sign-in, comparable to other connectors | One click |
| Effort for mojiroku | Setup wizard, bundling cloudflared, support | An account system and a relay to build and run | Done in this ADR |

C is chosen because the free version promises local processing and no sign-up, and the planned
paid tier with an account (see the growth plan, #255) is the natural place for B: it already gives
up "local only" in exchange for convenience. A is ruled out because it moves operations work onto
every user. When the account tier is designed, B is to be reconsidered there, with an opt-in per
user, end-to-end encryption between the Mac and Claude considered, and its own ADR.

No follow-up build issue is filed, since nothing is to be built for claude.ai now.

## Consequences

- `docs/guides/mcp.md` leads with the Settings buttons; the hand-written config stays as the manual path.
- The remote section of `docs/guides/mcp.md` stays documented as the developer's own setup (ADR-0025).
- The landing page is unchanged: since the 2026-12-19 homepage rewrite it does not feature MCP at
  all, by @daichi-hotta's choice, so the setup is described in the app and in `docs/guides/mcp.md` only.
- The app now writes into another app's settings file, but only after a click, only the `mojiroku`
  entry, and never over a file it cannot parse.
