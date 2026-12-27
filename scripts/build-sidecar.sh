#!/usr/bin/env bash
# Before tauri dev or build, compile mojiroku-llm, mojiroku-mcp and mojiroku-stt with target triple
# suffixes under src-tauri/binaries/ for externalBin. The just recipes run this automatically.
set -euo pipefail

cd "$(dirname "$0")/.."
TRIPLE="$(rustc -vV | sed -n 's/host: //p')"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
EXE=""
# macOS uses Metal without a feature. On Windows the GPU goes through Vulkan (needs the Vulkan SDK).
GPU=()
case "$TRIPLE" in
  *-windows-*)
    EXE=".exe"
    GPU=(--features vulkan)
    ;;
esac

# build <crate> [cargo arguments]
build() {
  local name="$1"
  shift
  cargo build --release -p "$name" "$@"
  mkdir -p src-tauri/binaries
  cp "$TARGET_DIR/release/$name$EXE" "src-tauri/binaries/$name-$TRIPLE$EXE"
  chmod +x "src-tauri/binaries/$name-$TRIPLE$EXE"
  echo "placed: src-tauri/binaries/$name-$TRIPLE$EXE"
}

# ${GPU[@]+...}: the bash 3.2 of macOS calls an empty list an unset variable.
build mojiroku-llm ${GPU[@]+"${GPU[@]}"}

# Bundle the MCP server as an externalBin.
#
# Claude Desktop or Claude Code launches MCP (ADR-0010). Use externalBin so the LLM signing and
# notarization checks cover both executables, including hardened runtime verification in release.yml.
#
# The webview has no shell permission. Only Rust launches the LLM.
#
# Use /Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp in client settings without a local build
# (docs/guides/mcp.md).
build mojiroku-mcp

# Cohere Transcribe through transcribe.cpp, which has its own ggml (ADR-0066).
build mojiroku-stt ${GPU[@]+"${GPU[@]}"}
