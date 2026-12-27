#!/usr/bin/env bash
# Cargo runner for tauri dev. Sign before launch with a stable identity to preserve macOS mic and
# screen capture permissions. See dev-codesign-setup.sh.
#
# Prefer MOJIROKU_DEV_SIGN_IDENTITY, then .mojiroku-dev-sign.env, then mojiroku-dev (ADR-0022). Apple
# Development identities use a stable Team ID. Reauthorize once after switching or renewal.
#
# The aarch64-apple-darwin runner in .cargo/config.toml receives the binary and arguments before
# launch through just, npm or cargo.
set -euo pipefail

BIN="$1"; shift

# Prefer explicit environment values over local configuration.
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -z "${MOJIROKU_DEV_SIGN_IDENTITY:-}" ] && [ -f "$REPO_ROOT/.mojiroku-dev-sign.env" ]; then
  # shellcheck disable=SC1091
  source "$REPO_ROOT/.mojiroku-dev-sign.env"
fi

IDENTITY="${MOJIROKU_DEV_SIGN_IDENTITY:-mojiroku-dev}"
BUNDLE_ID="com.daichihotta.mojiroku"

# Run unsigned if the certificate is absent.
if security find-identity -v -p codesigning 2>/dev/null | grep -Fq "$IDENTITY" \
   || security find-certificate -c "$IDENTITY" >/dev/null 2>&1; then
  codesign --force --sign "$IDENTITY" --identifier "$BUNDLE_ID" "$BIN" >/dev/null 2>&1 \
    || echo "[dev-sign-run] Signing failed. Continuing unsigned: $BIN" >&2
fi

exec "$BIN" "$@"
