#!/usr/bin/env bash
# Package the Phase 7 experiment with an ad hoc signature.
set -euo pipefail
cd "$(dirname "$0")"

APP="dist/MojirokuSpike.app"
BIN_NAME="MojirokuSpike"

# 1. Change the build tag to vary the code directory hash.
TAG="build-$(date +%Y%m%d-%H%M%S)"
echo "$TAG" > src/build_tag.txt
echo "[package] build_tag = $TAG"

# 2. Build in release mode.
cargo build --release
echo "[package] cargo build OK"

# 3. Assemble the app bundle.
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp Info.plist "$APP/Contents/Info.plist"
cp target/release/meeting-audio-spike "$APP/Contents/MacOS/$BIN_NAME"
chmod +x "$APP/Contents/MacOS/$BIN_NAME"

# 4. Apply a fresh deep ad hoc signature.
codesign --remove-signature "$APP" 2>/dev/null || true
codesign --force --deep --sign - "$APP"
echo "[package] Ad hoc signature verified:"
codesign -dvv "$APP" 2>&1 | grep -E "Identifier|Signature|CDHash|flags" || true

echo ""
echo "==================================================================="
echo " Built: $(pwd)/$APP"
echo "-------------------------------------------------------------------"
echo " Launch via 'open' for TCC attribution to the bundle ID:"
echo ""
echo "   open '$(pwd)/$APP' --args 25"
echo ""
echo " Play music or join a call during the 25-second capture."
echo "   Log: ~/Desktop/mojiroku-spike-log.txt"
echo "   WAV : ~/Desktop/mojiroku-spike-capture.wav  (play with afplay)"
echo ""
echo " Direct launch may attribute permissions to Terminal."
echo "    Use the following only for a smoke test:"
echo "   ./$APP/Contents/MacOS/$BIN_NAME 15"
echo "==================================================================="
