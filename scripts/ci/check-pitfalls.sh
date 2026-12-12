#!/usr/bin/env bash
# Fail when the code breaks a rule from AGENTS.md whose breakage is otherwise silent (Issue #168).
#
# Each rule here was enforced only by review before. A rule that a reviewer or agent has had to
# correct more than once belongs in this script (see AGENTS.md "検証の心構え").
#
# Usage: bash scripts/ci/check-pitfalls.sh   (from the repository root; needs cargo)
set -uo pipefail

failures=0
fail() {
  echo "::error::$1"
  failures=$((failures + 1))
}

# 1. mojiroku-core links whisper.cpp, so it must not pull in llama.cpp (ADR-0007). ggml symbols
#    collide: the link succeeds and whisper then returns 0 segments at run time.
#    --target all also covers dependencies that are only enabled on macOS.
if ! core_deps=$(cargo tree --locked -p mojiroku-core --target all -e normal,build --prefix none); then
  fail "cargo tree -p mojiroku-core failed"
elif llama=$(grep -E '^llama-cpp' <<<"$core_deps" | sort -u) && [ -n "$llama" ]; then
  fail "mojiroku-core depends on llama.cpp ($(tr '\n' ' ' <<<"$llama")). Keep llama.cpp in the mojiroku-llm sidecar (ADR-0007)."
fi

# 2. Calls into whisper.cpp / sherpa-onnx must go through mojiroku_core::ffi_guard::guard
#    (ADR-0021), because a C++ exception aborts the whole process. Only the files below call
#    these crates, and each call there is guarded. A new file that uses them fails here, so a
#    reviewer checks its calls before it is added to the list.
ffi_allowlist=(
  crates/mojiroku-core/src/stt/mod.rs
  crates/mojiroku-core/src/diarization/mod.rs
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
workflows=(.github/workflows/*.yml .github/workflows/*.yaml)
for wf in "${workflows[@]}"; do
  [ -f "$wf" ] || continue
  # Comments may name the trigger to forbid it, so only non-comment text counts.
  if grep -nE '^[^#]*pull_request_target' "$wf"; then
    fail "$wf uses pull_request_target, which runs fork code with this repository's secrets."
  fi
  if grep -nE '^[^#]*runs-on:.*self-hosted' "$wf"; then
    fail "$wf runs on a self-hosted runner. Fork PRs could run code on that machine."
  fi
  # Tags and branches can be moved; a commit SHA cannot. Local actions (./) are exempt.
  if grep -nE '^[^#]*uses:[[:space:]]*[^.[:space:]][^@[:space:]]*@' "$wf" | grep -vE '@[0-9a-f]{40}([[:space:]]|$)'; then
    fail "$wf has an action that is not pinned to a full commit SHA."
  fi
done

if [ "$failures" -gt 0 ]; then
  echo "$failures check(s) failed. The rules are in AGENTS.md."
  exit 1
fi
echo "All pitfall checks passed."
