#!/usr/bin/env bash
# Fail when the code breaks a rule from AGENTS.md whose breakage is otherwise silent (Issue #168).
#
# Each rule here was enforced only by review before. A rule that a reviewer or agent has had to
# correct more than once belongs in this script (see AGENTS.md).
#
# Usage: bash scripts/ci/check-pitfalls.sh   (from the repository root; needs cargo)
set -uo pipefail

failures=0
fail() {
  echo "::error::$1"
  failures=$((failures + 1))
}

# 1. whisper.cpp, llama.cpp and transcribe.cpp must never link into one binary (ADR-0007). ggml
#    symbols collide: the link succeeds and whisper then returns 0 segments at run time. Only the
#    mojiroku-llm sidecar may depend on llama.cpp and only mojiroku-stt on transcribe.cpp
#    (ADR-0066), so check every workspace crate, dev-dependencies too (test and example binaries
#    link mojiroku-core). --target all also covers macOS-only entries.
if ! members=$(cargo metadata --locked --no-deps --format-version 1 |
  python3 -c 'import json, sys; print("\n".join(p["name"] for p in json.load(sys.stdin)["packages"]))'); then
  fail "cargo metadata failed"
fi
for member in $members; do
  case "$member" in
    mojiroku-llm) others='^(whisper-rs|transcribe-cpp)' ;;
    mojiroku-stt) others='^(whisper-rs|llama-cpp)' ;;
    *) others='^(llama-cpp|transcribe-cpp)' ;;
  esac
  if ! deps=$(cargo tree --locked -p "$member" --target all -e normal,build,dev --prefix none); then
    fail "cargo tree -p $member failed"
  elif found=$(grep -E "$others" <<<"$deps" | sort -u) && [ -n "$found" ]; then
    fail "$member depends on another copy of ggml ($(tr '\n' ' ' <<<"$found")). Keep llama.cpp in the mojiroku-llm sidecar and transcribe.cpp in mojiroku-stt (ADR-0007, ADR-0066)."
  fi
done

# 2. Calls into whisper.cpp / sherpa-onnx must go through mojiroku_core::ffi_guard::guard
#    (ADR-0021), because a C++ exception aborts the whole process. Only the files below call
#    these crates, and each call there is guarded. A new file that uses them fails here, so a
#    reviewer checks its calls before it is added to the list.
ffi_allowlist=(
  crates/mojiroku-core/src/stt/mod.rs
  crates/mojiroku-core/src/diarization/mod.rs
  crates/mojiroku-core/src/diarization/nemotron.rs
  crates/mojiroku-core/src/first_use.rs
  # Developer tools, not part of the app.
  crates/mojiroku-core/examples/vad_spans_cli.rs
)
while IFS= read -r file; do
  allowed=false
  for a in "${ffi_allowlist[@]}"; do
    [ "$file" = "$a" ] && allowed=true
  done
  if ! $allowed; then
    fail "$file uses whisper_rs or sherpa_onnx directly. Call them inside mojiroku_core::ffi_guard::guard, then add the file to ffi_allowlist in $0 (ADR-0021)."
  fi
done < <(git ls-files '*.rs' ':!:vendor/**' | xargs grep -lE '\b(whisper_rs|sherpa_onnx)::|use (whisper_rs|sherpa_onnx)\b' 2>/dev/null)

# 3. GitHub Actions rules for this public repository (AGENTS.md "GitHub Actions").
#    Comments may name what they forbid, so each line is checked with its comment removed.
strip_comments() { sed -E 's/(^|[[:space:]])#.*$//' "$1"; }
# The review workflow is a copy shared with private repositories, where a self-hosted runner is
# allowed. Its expression picks GitHub-hosted runners whenever the repository is public. Any
# edit to it fails here, so a reviewer checks the guard again.
runs_on_allowlist=(
  "\${{ github.event.repository.private && fromJSON(vars.REVIEW_RUNS_ON || '\"ubuntu-latest\"') || 'ubuntu-latest' }}"
)
# Local composite actions (.github/actions/) run inside those workflows, so the same rules apply.
shopt -s globstar nullglob
workflows=(.github/workflows/*.yml .github/workflows/*.yaml .github/actions/**/action.yml .github/actions/**/action.yaml)
shopt -u globstar nullglob
for wf in "${workflows[@]}"; do
  [ -f "$wf" ] || continue
  code=$(strip_comments "$wf")
  if grep -nE 'pull_request_target' <<<"$code"; then
    fail "$wf uses pull_request_target, which runs fork code with this repository's secrets."
  fi
  # Only a literal GitHub-hosted label is accepted. A list, a labels: mapping or an expression
  # could name a self-hosted runner, and a text check cannot evaluate them.
  while IFS= read -r value; do
    value=$(sed -E 's/^[[:space:]]+|[[:space:]]+$//g; s/^"(.*)"$/\1/' <<<"$value")
    [[ "$value" =~ ^(ubuntu|macos|windows)-[A-Za-z0-9.-]+$ ]] && continue
    allowed=false
    for a in "${runs_on_allowlist[@]}"; do
      [ "$value" = "$a" ] && allowed=true
    done
    $allowed || fail "$wf has runs-on: '$value'. Use a literal GitHub-hosted label such as ubuntu-latest or macos-26."
  done < <(grep -E '^[[:space:]]*runs-on:' <<<"$code" | sed -E 's/^[[:space:]]*runs-on:[[:space:]]*//')
  # Tags and branches can be moved; a commit SHA cannot. Local actions (./) are exempt, and a
  # docker:// image must be pinned by digest.
  while IFS= read -r line; do
    ref=$(sed -E 's/^[[:space:]-]*uses:[[:space:]]*//; s/[[:space:]]+$//; s/^"(.*)"$/\1/' <<<"$line")
    case "$ref" in
      ./*) ;;
      docker://*@sha256:*) ;;
      docker://*) fail "$wf uses $ref. Pin the image by digest (@sha256:...)." ;;
      *) [[ "$ref" =~ @[0-9a-f]{40}$ ]] || fail "$wf uses $ref, which is not pinned to a full commit SHA." ;;
    esac
  done < <(grep -E '^[[:space:]-]*uses:' <<<"$code")
done

# 4. Keep operational names out of the public repository (AGENTS.md). A password
#    manager path (op://...), a home folder other than the placeholders below, or a daichi-hotta
#    repository other than the public mojiroku ones says where things live, not what to set.
#    vendor/ is third-party code and is not checked.
private_hits=$(git ls-files -z ':!:vendor/**' |
  xargs -0 grep -I -n -o -E 'op://[A-Za-z]|/Users/[A-Za-z0-9._-]+/|daichi-hotta/[A-Za-z0-9._-]+' 2>/dev/null |
  grep -v -E ':(/Users/(me|a|test|you)/|daichi-hotta/mojiroku(-releases)?)$')
if [ -n "$private_hits" ]; then
  echo "$private_hits"
  fail "Operational names in a public repository (above). Name the environment variable or secret to set instead, and keep where it lives out of the repository."
fi

# 5. LlamaSampler::sample() already accepts the token. A second accept() counts it twice, which broke
#    the grammar of a translation once and halved the length at which DRY sees a loop in a summary.
if accepts=$(git ls-files 'crates/mojiroku-llm/*.rs' | xargs grep -nE '\.accept\(' 2>/dev/null) && [ -n "$accepts" ]; then
  echo "$accepts"
  fail "accept() in crates/mojiroku-llm (above). sample() already accepts the token, so leave the call out."
fi

# 6. The vendored whisper.cpp has two changes that keep it from skipping speech (ADR-0069). An update would drop
#    them without an error, and whole sentences would be missing from long recordings again.
for change in 'single_timestamp_ending && seek + seek_delta + 100 < seek_end' 'decoder.seek_delta/2 + longest_pause'; do
  grep -qF "$change" vendor/whisper-rs-sys/whisper.cpp/src/whisper.cpp ||
    fail "The vendored whisper.cpp lost the change with '$change'. Put it back (ADR-0069)."
done

if [ "$failures" -gt 0 ]; then
  echo "$failures check(s) failed. The rules are in AGENTS.md."
  exit 1
fi
echo "All pitfall checks passed."
