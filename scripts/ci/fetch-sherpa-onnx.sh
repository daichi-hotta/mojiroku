#!/usr/bin/env bash
# Download the prebuilt sherpa-onnx library for CI (static on macOS and Windows, shared on Linux) and export
# SHERPA_ONNX_LIB_DIR.
#
# Why: sherpa-onnx-sys downloads this library into target/sherpa-onnx-prebuilt/, which
# Swatinem/rust-cache prunes. The restored build-script output then points at a missing
# directory and linking fails ("could not find native static library sherpa-onnx-c-api").
# Fetching it outside target/ and passing SHERPA_ONNX_LIB_DIR avoids that (Issue #169).
#
# Usage (in a GitHub Actions step): bash scripts/ci/fetch-sherpa-onnx.sh <linux-x64|osx-arm64|win-x64>
# When Cargo.lock moves to another sherpa-onnx-sys version, update VERSION and the hashes.
set -euo pipefail

VERSION=1.13.3
platform="${1:?usage: fetch-sherpa-onnx.sh <linux-x64|osx-arm64|win-x64>}"
case "$platform" in
  # Linux uses the shared libraries (see the sherpa-onnx entries in crates/mojiroku-core/Cargo.toml).
  linux-x64) kind=shared-lib; sha256=650d3da32694fa48e6e018f7087e4840aace56b3187a294a18ba3b9f51e80943 ;;
  osx-arm64) kind=static-lib; sha256=8a524849ea13db3abe667f5f785280b2396dee17856c912e22cb24d0344b9a5a ;;
  win-x64) kind=static-MT-Release-lib; sha256=f6555701d6397d74f1302b0666a661f32708b599a14a5fde80835d4902fcd315 ;;
  *) echo "unknown platform: $platform" >&2; exit 2 ;;
esac

cd "$(dirname "$0")/../.."
locked=$(grep -A1 '^name = "sherpa-onnx-sys"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
if [ "$locked" != "$VERSION" ]; then
  echo "::error::Cargo.lock has sherpa-onnx-sys $locked; update VERSION and the hashes in scripts/ci/fetch-sherpa-onnx.sh"
  exit 1
fi

name="sherpa-onnx-v${VERSION}-${platform}-${kind}"
dest="${RUNNER_TEMP:?RUNNER_TEMP is not set}"
# Git Bash on Windows: tar reads "D:\..." as a host name.
if command -v cygpath > /dev/null; then dest=$(cygpath -u "$dest"); fi
curl -sSfL -o "$dest/$name.tar.bz2" \
  "https://github.com/k2-fsa/sherpa-onnx/releases/download/v${VERSION}/$name.tar.bz2"
# sha256sum is not on macOS, and shasum is not in the Git Bash of Windows.
if command -v sha256sum > /dev/null; then check=(sha256sum -c -); else check=(shasum -a 256 -c -); fi
echo "$sha256  $dest/$name.tar.bz2" | "${check[@]}"
tar -xjf "$dest/$name.tar.bz2" -C "$dest"
lib="$dest/$name/lib"
if command -v cygpath > /dev/null; then lib=$(cygpath -m "$lib"); fi
echo "SHERPA_ONNX_LIB_DIR=$lib" >> "${GITHUB_ENV:?GITHUB_ENV is not set}"
# The build script copies the libraries next to the binaries, but its rpath link argument does not
# reach other packages, so nothing finds them there. Point the loader at them instead.
if [ "$kind" = shared-lib ]; then
  echo "LD_LIBRARY_PATH=$dest/$name/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" >> "$GITHUB_ENV"
fi
