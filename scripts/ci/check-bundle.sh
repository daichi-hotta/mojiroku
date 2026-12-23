#!/usr/bin/env bash
# Checks an app bundle the way Gatekeeper and TCC will see it, without Apple secrets (Issue #176).
# The PR build signs ad hoc (APPLE_SIGNING_IDENTITY=-), so this catches a broken bundle signature,
# a lost hardened runtime, wrong entitlements on any executable, or a missing permission string
# before release.yml signs with Developer ID. CI does not check notarization yet (#176).
#
#   bash scripts/ci/check-bundle.sh <path/to/mojiroku.app>
set -euo pipefail

app="${1:?usage: check-bundle.sh <app bundle>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
expected="$root/src-tauri/entitlements.plist"
problems=()

# Every nested executable must be signed and sealed into the bundle.
if ! codesign --verify --deep --strict --verbose=2 "$app" 2>&1; then
  problems+=("codesign --verify --deep --strict failed")
fi

# The bundler gives every executable the same entitlements (entitlements.plist says so).
# Compare them as data, so key order and formatting do not matter.
canonical() { plutil -convert json -o - -- "$1" | python3 -c 'import json,sys; print(json.dumps(json.load(sys.stdin), sort_keys=True))'; }
want="$(canonical "$expected")"
count=0
for exe in "$app"/Contents/MacOS/*; do
  [ -f "$exe" ] || continue
  count=$((count + 1))
  name="$(basename "$exe")"
  flags="$(codesign -dv "$exe" 2>&1 | sed -n 's/.*flags=0x[0-9a-f]*(\(.*\)).*/\1/p' || true)"
  case ",$flags," in
    *,runtime,*) ;;
    *) problems+=("$name: no hardened runtime (flags: ${flags:-none}); the microphone entitlement only matters with it") ;;
  esac
  got_file="$(mktemp)"
  codesign -d --entitlements - --xml "$exe" > "$got_file" 2>/dev/null || true
  if [ ! -s "$got_file" ]; then
    problems+=("$name: has no entitlements; without audio-input the hardened runtime denies the microphone")
  elif [ "$(canonical "$got_file")" != "$want" ]; then
    problems+=("$name: entitlements differ from src-tauri/entitlements.plist: $(canonical "$got_file")")
  fi
  rm -f "$got_file"
  echo "$name: flags=$flags"
done
for name in mojiroku-llm mojiroku-mcp mojiroku-stt; do
  [ -f "$app/Contents/MacOS/$name" ] || problems+=("Contents/MacOS has no $name")
done
[ "$count" -ge 4 ] || problems+=("expected the app and its three sidecars in Contents/MacOS, found $count")

# Without these strings macOS refuses the permission prompt outright.
for key in NSMicrophoneUsageDescription NSScreenCaptureUsageDescription; do
  value="$(/usr/libexec/PlistBuddy -c "Print :$key" "$app/Contents/Info.plist" 2>/dev/null || true)"
  [ -n "$value" ] || problems+=("Info.plist has no $key")
done

if [ "${#problems[@]}" -gt 0 ]; then
  for p in "${problems[@]}"; do echo "::error::$p"; done
  exit 1
fi
echo "Bundle checks passed for $count executables."
