#!/usr/bin/env bash
# Download the prebuilt sherpa-onnx static library for CI and export SHERPA_ONNX_LIB_DIR.
#
# Why: sherpa-onnx-sys downloads this library into target/sherpa-onnx-prebuilt/, which
# Swatinem/rust-cache prunes. The restored build-script output then points at a missing
# directory and linking fails ("could not find native static library sherpa-onnx-c-api").
# Fetching it outside target/ and passing SHERPA_ONNX_LIB_DIR avoids that (Issue #169).
#
# Usage (in a GitHub Actions step): bash scripts/ci/fetch-sherpa-onnx.sh <linux-x64|osx-arm64>
# When Cargo.lock moves to another sherpa-onnx-sys version, update VERSION and both hashes.
set -euo pipefail

VERSION=1.13.3
platform="${1:?usage: fetch-sherpa-onnx.sh <linux-x64|osx-arm64>}"
case "$platform" in
  linux-x64) sha256=f4908b2abdaadb24fc8885c2e671598b922a1a97fd07db14afea648bab459aac ;;
  osx-arm64) sha256=8a524849ea13db3abe667f5f785280b2396dee17856c912e22cb24d0344b9a5a ;;
  *) echo "unknown platform: $platform" >&2; exit 2 ;;
esac

cd "$(dirname "$0")/../.."
locked=$(grep -A1 '^name = "sherpa-onnx-sys"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
if [ "$locked" != "$VERSION" ]; then
  echo "::error::Cargo.lock has sherpa-onnx-sys $locked; update VERSION and the hashes in scripts/ci/fetch-sherpa-onnx.sh"
  exit 1
fi

name="sherpa-onnx-v${VERSION}-${platform}-static-lib"
dest="${RUNNER_TEMP:?RUNNER_TEMP is not set}"
curl -sSfL -o "$dest/$name.tar.bz2" \
  "https://github.com/k2-fsa/sherpa-onnx/releases/download/v${VERSION}/$name.tar.bz2"
# shasum exists on both ubuntu and macOS runners; sha256sum is not on macOS.
echo "$sha256  $dest/$name.tar.bz2" | shasum -a 256 -c -
tar -xjf "$dest/$name.tar.bz2" -C "$dest"
echo "SHERPA_ONNX_LIB_DIR=$dest/$name/lib" >> "${GITHUB_ENV:?GITHUB_ENV is not set}"
