# Search meeting notes from Claude

Claude Desktop and Claude Code can read your local history through the Model Context
Protocol (MCP). The server opens the database read-only and works even when the app
is closed. SQLite's write-ahead log allows concurrent reads.

The local server uses standard input and output (stdio) without a network connection
or subscription ([ADR-0010](../decisions/ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md)). Your Claude client can send tool results to its provider.

## Connect on your Mac

Update mojiroku if you have v0.5.4 or earlier. Newer versions include the signed
and notarized server here.

```
/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp
```

App updates keep this path. Open **Settings → Integrations → Claude** ([ADR-0053](../decisions/ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md)).

- **Claude Desktop** — Click **Connect** and restart Claude Desktop. Look for five
  mojiroku tools. Disconnecting leaves other MCP servers in place.
- **Claude Code** — Copy the command shown and run it once in Terminal. Use
  `/mcp` to check the connection and find the five tools.

## Questions to try

- “What did we decide at last week's MVP meeting?” Search with `search_meetings`, then call `get_meeting`.
- “What work is still open?” Use `list_open_todos` across all meetings.
- “What have we decided in our weekly meetings?” Find one with `search_meetings`, then call `get_series_digest`.
- “What did Alex say?” Use `get_meeting` with `include_transcript=true`.

## Tools

| Tool | Arguments | Result |
|---|---|---|
| `search_meetings` | `query` (string) | Full-text matches with title, date, time, excerpt and `recording_id` |
| `list_recent_meetings` | `limit` (default 20) | Recent recording IDs, titles, dates, times and durations |
| `get_meeting` | `recording_id`, `include_transcript` (default false) | Summary, metadata, speakers, each task's `done` status and optionally the transcript |
| `list_open_todos` | `limit` (default 50) | Open tasks, newest meeting first, and the overall count (`total`) |
| `get_series_digest` | `recording_id` from the series | Decisions and open tasks from the latest 12 meetings, plus the series size (`total`) |

A series groups titles that differ only by date or number. A single meeting, a default
title like “Meeting” or a recording app filename like “Zoom” returns a total of zero.
Create and edit notes in mojiroku.

## Manual setup

Claude Code uses the default database shown below. Override it with `--db <path>`
or the `MOJIROKU_DB` environment variable.

```bash
# Default database (recommended)
claude mcp add mojiroku /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp

# Explicit database path
claude mcp add mojiroku -- /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp \
  --db "$HOME/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db"
```

For Claude Desktop, add the mojiroku entry to
`~/Library/Application Support/Claude/claude_desktop_config.json`.

```json
{
  "mcpServers": {
    "mojiroku": {
      "command": "/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp"
    }
  }
}
```

To specify a database, add `"args": ["--db", "/Users/<you>/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db"]`
beside `command`. Reconnecting preserves `args`. Save and restart Claude Desktop.

## Web and mobile

Public access from claude.ai is still in development. We plan to offer a relay
for mojiroku account holders ([ADR-0053](../decisions/ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md)). The current `mojiroku-mcp --http`
and `workers/mcp-gateway/` setup serves one developer ([ADR-0025](../decisions/ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md)).
The `--relay` option lets that developer test the relay.

## Build from source

Both `just dev` and `just build` run `scripts/build-sidecar.sh`. You can also build
the server directly and point Claude at the resulting executable.

```bash
cargo build --release -p mojiroku-mcp
echo "$(pwd)/target/release/mojiroku-mcp"
```

The server depends on `mojiroku-core`. Building whisper.cpp requires CMake and
Xcode. The first build downloads prebuilt sherpa-onnx libraries.
In stdio mode, reserve stdout for JSON-RPC and send all logs to stderr.
