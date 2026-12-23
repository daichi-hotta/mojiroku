#!/usr/bin/env bash
# Generate the Tauri v2 updater manifest.
#
# Usage
#   scripts/make-updater-manifest.sh <VERSION> <SIG_PATH> [NOTES] [SHA] > latest.json
#
# Match VERSION to tauri.conf.json. SIG_PATH points to the single-line base64 .app.tar.gz.sig. NOTES
# and SHA are optional. Callers append the commit to release notes.
#
# Preserve the signature verbatim except the trailing newline. Use jq --arg for JSON escaping. Set
# UPDATER_URL to the versioned R2 URL
#   https://mojiroku.com/releases/v<VERSION>/mojiroku-macos-aarch64.app.tar.gz。ADR-0055）。
# Versioned paths keep archives paired with signatures. Otherwise use stable GitHub filenames and
# latest. Verify drafts before publishing to switch atomically.
set -euo pipefail

VERSION="${1:?VERSION required}"
SIG_PATH="${2:?SIG_PATH required}"
NOTES="${3:-}"
# Reserved for future use. Callers currently assemble notes.
SHA="${4:-}"

if [ ! -f "$SIG_PATH" ]; then
  echo "make-updater-manifest: signature file not found: $SIG_PATH" >&2
  exit 1
fi

SIG="$(cat "$SIG_PATH")"            # Single-line base64 without trailing newline.
PUB_DATE="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
URL="${UPDATER_URL:-https://github.com/daichi-hotta/mojiroku-releases/releases/latest/download/mojiroku-macos-aarch64.app.tar.gz}"
case "$URL" in
  https://mojiroku.com/releases/v"$VERSION"/mojiroku-macos-aarch64.app.tar.gz) ;;
  https://github.com/daichi-hotta/mojiroku-releases/releases/latest/download/mojiroku-macos-aarch64.app.tar.gz) ;;
  *)
    echo "make-updater-manifest: unexpected UPDATER_URL: $URL" >&2
    exit 1
    ;;
esac

jq -n \
  --arg v "$VERSION" \
  --arg sig "$SIG" \
  --arg notes "$NOTES" \
  --arg date "$PUB_DATE" \
  --arg url "$URL" \
  '{version: $v, notes: $notes, pub_date: $date, platforms: {"darwin-aarch64": {signature: $sig, url: $url}}}'
