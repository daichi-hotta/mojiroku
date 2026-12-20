#!/usr/bin/env python3
"""Decide whether a CI run needs the app E2E (eval/app/run.py).

The `macos mic` and `macos meeting` jobs in ci.yml run the real app on hosted Macs, about
16 and 15 minutes after the build.
A PR whose every changed file is on the list below cannot change the app bundle or the
E2E, so it skips that part. Anything else, including a path this list does not know,
runs the whole E2E: a file added later is checked until someone lists it here.

    full  microphone and meeting: any push or manual run, and every PR with a file not
          on the list
    none  no app E2E: PRs that change only the files on the list

The jobs themselves always run and report success or failure, so required checks and the
agent's merge gate (ADR-0049) never wait on a skipped check.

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
    ".github/actions/agent-setup/*",
    ".github/workflows/*",
    "scripts/agent/*",
    "eval/diarization/*",
]

# Exceptions to the list above. eval/pipeline and eval/stt are not listed at all: the app
# E2E imports from both (join_clips, score) and plays the clips eval/stt/download.py fetches.
INSIDE_APP = [
    ".github/workflows/ci.yml",
]


def outside_app(path: str) -> bool:
    if any(fnmatch.fnmatchcase(path, p) for p in INSIDE_APP):
        return False
    return any(fnmatch.fnmatchcase(path, p) for p in OUTSIDE_APP)


def decide(event: str, paths: list[str]) -> tuple[str, str]:
    if event != "pull_request":
        return "full", f"{event or 'unknown'} event"
    paths = [p.strip() for p in paths if p.strip()]
    if not paths:
        # A PR with no file changes. A diff that fails stops the job before this script.
        return "full", "no changed files found"
    inside = [p for p in paths if not outside_app(p)]
    if inside:
        more = f" and {len(inside) - 1} more" if len(inside) > 1 else ""
        return "full", f"changes {inside[0]}{more}"
    return "none", "no changed file reaches the app"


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
