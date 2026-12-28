# Search meeting notes from Claude

Claude Desktop and Claude Code can read your local mojiroku history through the Model Context Protocol (MCP). The server opens the SQLite database read-only and works even when mojiroku is closed, using SQLite write-ahead logging (WAL) for concurrent reads.

The local server communicates over stdio without a network connection or subscription ([ADR-0010](../decisions/ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md)). Your Claude client can send tool results, including transcript text, to its provider.

## Connect on your Mac

Update to a version newer than v0.5.4 so the signed and notarized MCP binary is bundled at:

```text
/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp
```

App updates preserve this path. Open **Settings → Integrations → Claude** ([ADR-0053](../decisions/ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md)):

| Client | Setup |
|---|---|
| Claude Desktop | Click **Connect** and restart Claude Desktop. Confirm the five mojiroku tools appear. Disconnecting leaves other MCP servers untouched. |
| Claude Code | Copy the command shown in Settings and run it once in Terminal. Run `/mcp` to verify the five tools are connected. |

## Example prompts

- "What did we decide at last week's MVP meeting?" (`search_meetings`, then `get_meeting`)
- "What work is still open?" (`list_open_todos`)
- "What have we decided in our weekly meetings?" (`search_meetings`, then `get_series_digest`)
- "What did Alex say?" (`get_meeting` with `include_transcript=true`)

## Tools

| Tool | Arguments | Result |
|---|---|---|
| `search_meetings` | `query` (string) | Full-text matches in titles, transcripts, names of speakers and participants, minutes, and other summaries, with title, date, time, excerpt, and `recording_id` |
| `list_recent_meetings` | `limit` (default 20) | Recent recording IDs, titles, dates, times, and durations |
| `get_meeting` | `recording_id`, `include_transcript` (default `false`) | Summary, metadata, speakers, task `done` states, and optional transcript with one line per speaker turn (once a line has 1,000 characters, the speaker's next saved line starts a new one) |
| `list_open_todos` | `limit` (default 50) | Open tasks ordered newest meeting first, plus total count (`total`) |
| `get_series_digest` | `recording_id` from the series | Decisions and open tasks across the latest 12 meetings in the series, plus series size (`total`) |

A series groups recordings whose titles differ only by a date or sequence number. Single meetings, default titles like "Meeting", or app names like "Zoom" return `total: 0`. Create and edit notes inside mojiroku.

## Manual setup

Claude Code uses the default database path automatically. Override it with `--db <path>` or the `MOJIROKU_DB` environment variable.

```bash
# Default database (recommended)
claude mcp add mojiroku /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp

# Explicit database path
claude mcp add mojiroku -- /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp \
  --db "$HOME/Library/Application Support/com.daichihotta.mojiroku/mojiroku.db"
```

For Claude Desktop, add this entry to `~/Library/Application Support/Claude/claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "mojiroku": {
      "command": "/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp"
    }
  }
}
```

To point at a custom database, add `"args": ["--db", "/Users/<you>/Library/Application Support/com.daichihotta.mojiroku/mojiroku.db"]` beside `command`. Reconnecting preserves `args`. Save the file and restart Claude Desktop.

## Web and mobile (in development)

Public access from claude.ai is not shipped yet. We plan to offer a relay for users with optional mojiroku accounts ([ADR-0053](../decisions/ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md)). The existing `mojiroku-mcp --http` and `workers/mcp-gateway/` setup is a single-developer setup ([ADR-0025](../decisions/ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md)), and `--relay` tests the relay path for one Mac.

## Build from source

`just dev` and `just build` run `scripts/build-sidecar.sh`. To build only the MCP server and point Claude at it:

```bash
cargo build --release -p mojiroku-mcp
echo "$(pwd)/target/release/mojiroku-mcp"
```

Building `mojiroku-mcp` builds `mojiroku-core` (which needs CMake and Xcode for `whisper.cpp` and downloads prebuilt `sherpa-onnx` libraries on the first run). In stdio mode, stdout is reserved for JSON-RPC and all logs go to stderr.
