#!/usr/bin/env bash
# Checks what a user downloads the way Gatekeeper will: the Developer ID signature, notarization
# and stapled tickets of the .app, the .dmg and (for a release) the updater .app.tar.gz (Issue #176).
# release.yml runs it before publishing, and signed.yml runs it on every develop push, so a change
# that breaks signing shows up on develop and not on release day.
#
#   bash scripts/ci/verify-notarized.sh <mojiroku.app> <mojiroku.dmg> [<mojiroku.app.tar.gz>]
set -euo pipefail

app="${1:?usage: verify-notarized.sh <app> <dmg> [updater .app.tar.gz]}"
dmg="${2:?usage: verify-notarized.sh <app> <dmg> [updater .app.tar.gz]}"
updater="${3:-}"

# Runs a command, and fails with its output unless it succeeds and prints the expected text.
expect() {
  local want="$1" what="$2"; shift 2
  local out
  if ! out="$("$@" 2>&1)" || ! grep -Eq -- "$want" <<< "$out"; then
    printf '%s\n' "$out"
    echo "::error::$what"
    exit 1
  fi
}

expect '' "$app: the bundle signature is broken" codesign --verify --deep --strict --verbose=2 "$app"
expect 'Authority=Developer ID Application' "$app: not signed with Developer ID" codesign -dvv "$app"
expect '' "$app: no stapled notarization ticket" xcrun stapler validate "$app"
expect 'Notarized Developer ID' "$app: Gatekeeper does not accept it as notarized" spctl -a -vv -t exec "$app"
# The sidecars are spawned on their own (mojiroku-mcp by Claude Desktop and Claude Code), so
# Gatekeeper stops them unless they carry the hardened runtime too.
for exe in mojiroku-llm mojiroku-mcp mojiroku-stt; do
  expect 'flags=.*\(.*runtime.*\)' "$exe: no hardened runtime" codesign -d --verbose "$app/Contents/MacOS/$exe"
done

if [ -n "$updater" ]; then
  # The auto-update download: unpack it and check the app inside.
  dir="$(mktemp -d)"
  tar -xzf "$updater" -C "$dir"
  expect '' "$updater: the app inside has a broken signature" codesign --verify --deep --strict "$dir/mojiroku.app"
  expect '' "$updater: the app inside has no stapled ticket" xcrun stapler validate "$dir/mojiroku.app"
  rm -rf "$dir"
fi

expect '' "$dmg: no stapled notarization ticket" xcrun stapler validate "$dmg"
expect 'accepted' "$dmg: Gatekeeper does not accept it" \
  spctl -a -vv -t open --context context:primary-signature "$dmg"
echo "Apple signature and notarization verified: $app, $dmg${updater:+, $updater}"
