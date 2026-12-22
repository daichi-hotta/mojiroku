#!/usr/bin/env python3
"""Decide whether a CI run needs the app E2E (eval/app/run.py).

Only pull requests to develop may take a shorter path. Unknown paths and an
empty diff keep the full suite. The workflow always reports its required checks.

Reads changed paths, one per line, unquoted and with both sides of a rename
(`git -c core.quotePath=false diff --no-renames --name-only`), on stdin. Writes `scope=<value>` to the file named by GITHUB_OUTPUT when
set, and prints the scope and the reason.
"""

from __future__ import annotations

import fnmatch
import os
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
    ".github/ISSUE_TEMPLATE/*",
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


def matches(path: str, patterns: list[str]) -> bool:
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


def decide(event: str, paths: list[str]) -> tuple[str, str]:
    if event != "pull_request":
        return "full", f"{event or 'unknown'} event"
    paths = [p for p in paths if p.strip()]
    if not paths:
        # A PR with no file changes. A diff that fails stops the job before this script.
        return "full", "no changed files found"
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
    scope, reason = decide(os.environ.get("EVENT", ""), sys.stdin.read().splitlines())
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as f:
            f.write(f"scope={scope}\n")
    print(f"App E2E scope: {scope} ({reason})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
