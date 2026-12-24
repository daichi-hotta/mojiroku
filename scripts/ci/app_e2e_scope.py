#!/usr/bin/env python3
"""Decide whether a CI run needs the app E2E (eval/app/run.py).

Pull requests to develop may take a shorter path, and so does a merge into
develop (MERGED=true), whose recordings the Signed build makes. Unknown paths and
an empty diff keep the full suite. The workflow always reports its required checks.

Reads changed paths, one per line, unquoted and with both sides of a rename
(`git -c core.quotePath=false diff --no-renames --name-only`), on stdin. Writes `scope=<value>` to the file named by GITHUB_OUTPUT when
set, and prints the scope and the reason.
"""

from __future__ import annotations

import fnmatch
import os
import re
import subprocess
import sys

# Never part of the app bundle, its build or the app E2E. fnmatch's * also matches /.
# LICENSE and NOTICE are left off because Tauri bundles them.
OUTSIDE_APP = [
    "*.md",
    "docs/*",
    "landing/*",
    "workers/*",
    "design/*",
    "spikes/*",
    ".editorconfig",
    ".claude/*",
    "scripts/agent/*",
    "eval/diarization/*",
]

# Browser tests exercise these screens. Keep labels, recording controls,
# shared state and the Tauri bridge on the real Mac path.
BROWSER_ONLY = [
    "frontend/src/index.css",
    "frontend/src/features/history/*",
    "frontend/src/features/digest/*",
    "frontend/src/features/speakers/*",
    "frontend/src/features/integrations/*",
    "frontend/src/features/update/*",
    "frontend/src/*.test.ts",
    "frontend/src/*.test.tsx",
    "frontend/e2e/*",
]

# These changes still need the Mac build and tests, plus the Linux audio
# pipeline, but do not change either recording flow.
BUILD_ONLY = [
    ".github/actions/agent-setup/*",
    ".github/workflows/agent.yml",
    "crates/mojiroku-core/src/calendar/*",
    "crates/mojiroku-core/src/export/*",
    "crates/mojiroku-mcp/src/*",
]


# Only the app's version fields may differ. Compare the complete blobs, including
# both root records in npm locks, so a dependency bump cannot ride along.
VERSION_LINES = {
    "package.json": (4,),
    "frontend/package.json": (4,),
    "package-lock.json": (3, 9),
    "frontend/package-lock.json": (3, 9),
    "src-tauri/tauri.conf.json": (4,),
    "src-tauri/Cargo.toml": (3,),
    "Cargo.lock": (),
}


def version_only(before: dict[str, bytes], after: dict[str, bytes]) -> bool:
    versions = set()
    for path, numbers in VERSION_LINES.items():
        old = before[path].splitlines(keepends=True)
        new = after[path].splitlines(keepends=True)
        if path == "Cargo.lock":
            names = [i for i, line in enumerate(old) if line == b'name = "mojiroku"\n']
            if len(names) != 1:
                return False
            numbers = (names[0] + 2,)
        for number in numbers:
            i = number - 1
            if min(len(old), len(new)) <= i:
                return False
            prefix = b'version = ' if not path.endswith(".json") else (
                b'      "version": ' if number == 9 else b'  "version": '
            )
            pattern = prefix + rb'"([0-9]+\.[0-9]+\.[0-9]+)"' + (b',' if path.endswith(".json") else b'') + b'\n'
            a, b = re.fullmatch(pattern, old[i]), re.fullmatch(pattern, new[i])
            if not a or not b or a[1] == b[1]:
                return False
            versions.add((a[1], b[1]))
            old[i] = new[i]
        if old != new:
            return False
    return len(versions) == 1


def release_diff() -> bool:
    def blobs(ref: str) -> dict[str, bytes]:
        return {p: subprocess.check_output(["git", "show", f"{ref}:{p}"]) for p in VERSION_LINES}

    try:
        subprocess.run(["git", "diff", "--quiet", "--diff-filter=T", "HEAD^1", "HEAD"], check=True)
        return version_only(blobs("HEAD^1"), blobs("HEAD"))
    except (OSError, subprocess.CalledProcessError):
        return False


def matches(path: str, patterns: list[str]) -> bool:
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


def decide(event: str, paths: list[str], merged: bool = False) -> tuple[str, str]:
    if merged:
        return "build", "merged into develop, the Signed build makes the recordings"
    if event != "pull_request":
        return "full", f"{event or 'unknown'} event"
    paths = [p for p in paths if p.strip()]
    if not paths:
        # A PR with no file changes. A diff that fails stops the job before this script.
        return "full", "no changed files found"
    release = [p for p in paths if not p.startswith("docs/release-notes/")]
    if set(release) == VERSION_LINES.keys() and release_diff():
        return "build", "only the app version and release notes changed"
    inside = [p for p in paths if not matches(p, OUTSIDE_APP)]
    if not inside:
        return "none", "no changed file reaches the app"
    native = [p for p in inside if not matches(p, BROWSER_ONLY)]
    if not native:
        return "browser", "browser coverage for isolated frontend changes"
    if all(matches(p, BUILD_ONLY) for p in native):
        return "build", "native build and pipeline without recording"
    more = f" and {len(inside) - 1} more" if len(inside) > 1 else ""
    return "full", f"changes {inside[0]}{more}"


def main() -> int:
    scope, reason = decide(
        os.environ.get("EVENT", ""),
        sys.stdin.read().splitlines(),
        os.environ.get("MERGED") == "true",
    )
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as f:
            f.write(f"scope={scope}\n")
    print(f"App E2E scope: {scope} ({reason})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
