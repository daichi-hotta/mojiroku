#!/bin/bash
# Build release notes from non-merge commits in a Git range.
#
# Read source history because releases live in another repository.
#
# Usage
#   scripts/release-notes.sh <git-range>
# Use HEAD^..HEAD after a main merge or origin/main..origin/develop for a preview.
#
# Group Conventional Commits by type (docs/CONTRIBUTING.md).
set -euo pipefail

RANGE="${1:?usage: release-notes.sh <git-range>}"

subjects=$(git log --no-merges --pretty=format:'%s' "$RANGE")

# Prefer reviewed notes from the range endpoint, never from the working tree.
# Both two-dot and three-dot ranges end at their right-hand revision; an omitted
# endpoint has the same HEAD meaning as git log. A single revision is also valid.
TARGET_REF="$RANGE"
if [[ "$RANGE" == *..* ]]; then TARGET_REF="${RANGE##*..}"; fi
TARGET_REF="${TARGET_REF:-HEAD}"
TARGET=$(git rev-parse --verify --end-of-options "${TARGET_REF}^{commit}" 2>/dev/null || true)
VERSION=""
if [ -n "$TARGET" ]; then
  VERSION=$(git show "$TARGET:src-tauri/tauri.conf.json" 2>/dev/null | python3 -c '
import json, re, sys
version = json.load(sys.stdin).get("version", "")
if isinstance(version, str) and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?", version):
    print(version)
' 2>/dev/null || true)
fi
if [ -n "$VERSION" ]; then
  # docs/release-notes-v<version>.md is the path used up to v0.7.1.
  for NOTES_PATH in "docs/release-notes/v$VERSION.md" "docs/release-notes-v$VERSION.md"; do
    if git cat-file -e "$TARGET:$NOTES_PATH" 2>/dev/null; then
      git show "$TARGET:$NOTES_PATH"
      exit 0
    fi
  done
fi

if [ -z "$subjects" ]; then
  # Flag empty ranges because they often indicate an incorrect revision.
  echo "（このリリースに含まれる変更を取得できませんでした）"
  exit 0
fi

# Require delimiters so feat and feat(core) match but feature-flag does not.
feats=$(printf '%s\n' "$subjects" | grep -E '^feat[(:]' || true)
fixes=$(printf '%s\n' "$subjects" | grep -E '^fix[(:]' || true)
others=$(printf '%s\n' "$subjects" | grep -Ev '^(feat|fix)[(:]' || true)

emit_section() {
  local heading="$1" lines="$2"
  [ -z "$lines" ] && return 0
  printf '### %s\n' "$heading"
  printf '%s\n' "$lines" | sed 's/^/- /'
  printf '\n'
}

# These fallback headings appear in the app's update dialog.
emit_section "新機能" "$feats"
emit_section "修正" "$fixes"
emit_section "その他" "$others"
