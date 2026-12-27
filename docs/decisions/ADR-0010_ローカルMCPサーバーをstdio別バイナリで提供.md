# 0010. Expose local meeting history through a separate read-only stdio MCP server

- Status: Accepted, externalBin exclusion withdrawn 2026-09-03 (see Consequences)
- Date: 2026-06-26

## Context

A key [roadmap](../product/roadmap.md) goal is to search and read local minutes from
Claude and other clients. Beta-1 and Phase 2b store recordings, transcripts, summaries
and speakers in `SqliteStore` (`mojiroku.db`, WAL and FTS5 trigram). We can reuse
`list_recordings`, `get_recording_detail` and `search_recordings`. The questions are
who starts the server and how it can safely read the database.

## Decision

Build `crates/mojiroku-mcp` with the official Rust SDK `rmcp` 1.8.0. Claude Desktop
or Claude Code starts it over stdio. It can read history while the app is closed,
with no HTTP listener or hosting cost. The app starts only its summary sidecar
([ADR-0007](./ADR-0007_要約llamaを別バイナリsidecarに分離.md)). Pure Rust `rmcp` needs neither ONNX Runtime nor ggml and runs separately.

The original decision excluded Tauri `externalBin` registration. Since 2026-09-03 we
register it for signing and notarization only. `scripts/build-sidecar.sh` puts it at
`src-tauri/binaries/mojiroku-mcp-<triple>` for bundling in `Contents/MacOS/mojiroku-mcp`.

### Read-only access

The app and reader may update independently. Normal `open()` would migrate the app's
database and set `journal_mode`. Instead `SqliteStore::open_readonly` does neither.
Check `PRAGMA user_version` and return `Err` for newer schemas. Read older schemas
such as v2 where possible. Return an empty Vec if the `speakers` table is absent.

Open a read-write OS handle but issue no writes. Strict `SQLITE_OPEN_READ_ONLY` can
prevent creation of WAL `-shm` and `-wal` files while the app is closed. We verified
reads with the app closed on a real database with 1.5 MB of uncheckpointed WAL.

### Tools

Keep results compact for the model. Include titles, dates and speaker names where
applicable so the model can cite meetings.

- `search_meetings(query)` returns matches with title, created_at, snippet and recording_id.
- `get_meeting(recording_id, include_transcript=false)` returns summary, metadata and
  speaker names. Full transcripts can exceed 18,000 characters, so request one explicitly
  with `include_transcript=true`. Originally formatted with `summarize::transcript_to_text`,
  each line now uses `summarize::transcript_with_speaker_names` (Issue #291) to expose
  corrected speakers. Prefer display name, then `speakers.label`, then the default
  label for missing rows. A summary prompt for a model on the Mac has the names too (ADR-0082).
- `list_recent_meetings(limit=20)` returns recent meeting metadata.

Reserve stdout for JSON-RPC and direct tracing and panic hooks to stderr. We verified
the raw `initialize` → `tools/list` → `tools/call` exchange.

## Consequences

Users configure absolute binary and database paths in their [MCP client](../guides/mcp.md).
Beta provides instructions. A generator or UI toggle can come later. Write tools,
authentication and multiple databases are out of scope.

Initially users pointed to dev or release binaries. **Update, 2026-09-03 (Issue #63)**.
Use `/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp`. Tauri `externalBin`
uses the LLM sidecar's hardened runtime signing and notarization path. Since v0.4.0
`release.yml` checks runtime flags for each binary in `Contents/MacOS/`. We could
not confirm equivalent signing for Mach-O bundle resources. The webview still has no
shell permission (`capabilities/default.json`). Only Rust launches `mojiroku-llm`.
Bundling adds no new launch path.

## Verification

- `cargo test -p mojiroku-core` covers no migration, rejection of future schemas and v2 reads.
- Called all three tools over stdio on five real recordings including a 54-minute meeting.
  Verified hits, summaries, speakers, transcripts, missing-ID errors and clean stdout.
- End-to-end check with registration in Claude Code.
