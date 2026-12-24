#!/usr/bin/env bash
# Before tauri dev or build, compile mojiroku-llm, mojiroku-mcp and mojiroku-stt with target triple
# suffixes under src-tauri/binaries/ for externalBin. The just recipes run this automatically.
set -euo pipefail

cd "$(dirname "$0")/.."
TRIPLE="$(rustc -vV | sed -n 's/host: //p')"

cargo build --release -p mojiroku-llm
mkdir -p src-tauri/binaries
cp "target/release/mojiroku-llm" "src-tauri/binaries/mojiroku-llm-${TRIPLE}"
chmod +x "src-tauri/binaries/mojiroku-llm-${TRIPLE}"
echo "placed: src-tauri/binaries/mojiroku-llm-${TRIPLE}"

# Bundle the MCP server as an externalBin.
#
# Claude Desktop or Claude Code launches MCP (ADR-0010). Use externalBin so the LLM signing and
# notarization checks cover both executables, including hardened runtime verification in release.yml.
#
# The webview has no shell permission. Only Rust launches the LLM.
#
# Use /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp in client settings without a local build
# (docs/guides/mcp.md).
cargo build --release -p mojiroku-mcp
cp "target/release/mojiroku-mcp" "src-tauri/binaries/mojiroku-mcp-${TRIPLE}"
chmod +x "src-tauri/binaries/mojiroku-mcp-${TRIPLE}"
echo "placed: src-tauri/binaries/mojiroku-mcp-${TRIPLE}"

# Cohere Transcribe through transcribe.cpp, which has its own ggml (ADR-0066).
cargo build --release -p mojiroku-stt
cp "target/release/mojiroku-stt" "src-tauri/binaries/mojiroku-stt-${TRIPLE}"
chmod +x "src-tauri/binaries/mojiroku-stt-${TRIPLE}"
echo "placed: src-tauri/binaries/mojiroku-stt-${TRIPLE}"
