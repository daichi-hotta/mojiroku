# 0053. Connect Claude on the same Mac in one click, and reach claude.ai through a mojiroku relay

- Status: Accepted (@daichi-hotta chose the relay, and accounts as its boundary, on 2026-12-21). Part 1 is built in PR #264; part 2 in #265, first for the developer alone (2026-12-22) and for others after accounts (#266).
- Date: 2026-12-21
- Related: [ADR-0010](ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md) (the stdio server), [ADR-0025](ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md) (the developer's claude.ai path), Issue #199, Issue #198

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
| Security | Every user operates an internet-facing endpoint; one mistake exposes their meetings | One breach could expose every connected user's meetings; needs accounts, per-Mac tokens, revocation and abuse limits | No new surface |
| Effort for users | Too high for the first target users (students, hobbyists) | Sign in, turn it on in Settings, add one connector URL in claude.ai | One click |
| Effort for mojiroku | Setup wizard, bundling cloudflared, support | Accounts and a relay to build and run | None |

B is chosen: it is the only option a non-technical user can finish. A is ruled out because it
moves operations work onto every user; C leaves claude.ai web and mobile to the developer only.

**A mojiroku account draws the line** (@daichi-hotta, 2026-12-21). Without an account, no meeting
content reaches a server that mojiroku runs: the local features, Claude Desktop and Claude Code
(part 1) need none. Integrations with the user's own services (BYOK summaries, Notion, Slack,
calendar) keep sending only to those services, and only once the user sets them up. With an
account, the user can turn on features that run on mojiroku's servers, one by one; the relay is the
first. Accounts are #266.

The shape of B, to be detailed and built in #265:

- **Opt-in on the Mac, for a signed-in account.** Settings › Integrations › Claude gets a
  "claude.ai" row that is off by default, is offered only when signed in, and says that what Claude
  reads passes through mojiroku's server. Turning it on registers this Mac under the account (a
  device ID and secret, kept in the keychain) and opens one outbound WebSocket. Nothing listens on
  the Mac, so no tunnel, port or Cloudflare account is needed.
- **Sign-in with the same account.** The user adds `https://mcp.mojiroku.com/mcp` as a custom
  connector. The gateway's `/authorize` page signs in with the mojiroku account and lists that
  account's Macs; the grant is bound to the chosen Mac. Turning the row off, Disconnect, signing out
  or deleting the account revokes it.
- **Relay.** The Worker keeps today's OAuth 2.1 checks (claude.ai callbacks only, S256 PKCE). After a
  token is checked, it hands the request to the Durable Object of that Mac, which forwards it over
  the Mac's WebSocket and streams the answer back. Bodies are never stored or logged. When the Mac is
  offline the gateway returns the named causes from #198 (`tunnel_down` becomes "the Mac is not
  connected").
- **What mojiroku promises, in the privacy policy and the app** (@daichi-hotta, 2026-12-21): the
  relay keeps no meeting content (it exists only in memory while one request is forwarded), nobody at
  mojiroku reads it, and it is never used to train AI. Each promise must hold in the code and be
  tested. The wording must not claim end-to-end encryption: claude.ai has to read plain text, so the
  relay handles it in memory. What Claude does with it follows Anthropic's terms, which mojiroku
  cannot promise for.
- **On the Mac,** the same read-only server code answers (`mojiroku-mcp`, ADR-0010), so the three
  tools and their read-only guarantee do not change. Whether the app spawns it in a relay mode or a
  login agent runs it is decided in the build issue (the app does not spawn it today).
- **Cost.** Start inside Cloudflare's free tier with WebSocket hibernation. Whether the feature stays
  free or moves to the planned paid tier (#254) is decided when usage is known.
- **Order: the relay first, for one Mac; accounts after** (@daichi-hotta, 2026-12-22). The relay part
  is built before #266 and serves only the developer, behind today's passphrase, as a test of the
  design on a real network. It replaces the tunnel, whose port 7844 some networks block. Anyone else
  gets it only once accounts exist.
  - The gateway knows one device ID and the SHA-256 of its secret, from Worker secrets. Setting the
    device ID switches `/mcp` from the tunnel to the relay, and removing it switches back. #266
    replaces these two values with a device table; the Mac side does not change.
  - `mojiroku-mcp --relay <URL> --device <ID>` runs as a login agent and dials out. It has no listener.
    Whether the app starts it for other users stays open in #265.
  - Each MCP request gets one JSON answer, without MCP sessions or open streams: the tools are
    read-only and never send anything on their own, so a dropped connection loses no state.
  - What this test cannot show is separation between accounts, revocation and load. #265 still has to
    prove those with a second account.
- **The developer's ADR-0025 setup** (passphrase, shared origin token, tunnel to one Mac) keeps
  working until the relay replaces it, then it is removed.

## Consequences

- `docs/guides/mcp.md` leads with the Settings buttons; the hand-written config stays as the manual path.
- `docs/guides/mcp.md` says that claude.ai access waits for the relay. The developer's own setup
  (ADR-0025) is kept outside the repository (2026-12-21) until the relay replaces it.
- The privacy policy and the app's privacy section must name the relay before it ships, and the
  README / ADR-0027 claim of "local, nothing sent" is to be reworded to name the account line (#266).
- The landing page is unchanged: since the 2026-12-19 homepage rewrite it does not feature MCP at
  all, by @daichi-hotta's choice, so the setup is described in the app and in `docs/guides/mcp.md` only.
- The app now writes into another app's settings file, but only after a click, only the `mojiroku`
  entry, and never over a file it cannot parse.
