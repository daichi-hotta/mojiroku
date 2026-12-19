#!/usr/bin/env python3
"""Decide whether a CI run needs the app E2E (eval/app/run.py).

The `macos` job in ci.yml runs the real app on a hosted Mac, which takes about 28 minutes.
A PR whose every changed file is on the list below cannot change the app bundle or the
E2E, so it skips that part. Anything else, including a path this list does not know,
runs the whole E2E: a file added later is checked until someone lists it here.

    full  microphone and meeting: any push or manual run, and every PR with a file not
          on the list
    none  no app E2E: PRs that change only the files on the list

The job itself always runs and reports success or failure, so required checks and the
agent's merge gate (ADR-0049) never wait on a skipped check.

Reads changed paths, one per line, unquoted (`git -c core.quotePath=false diff
--name-only`), on stdin. Writes `scope=<value>` to the file named by GITHUB_OUTPUT when
set, and prints the scope and the reason.
"""

from __future__ import annotations

import fnmatch
import os
import sys

# Never part of the app bundle, its build or the app E2E. fnmatch's * also matches /.
OUTSIDE_APP = [
    "*.md",
    "docs/*",
    "landing/*",
    "workers/*",
    "design/*",
    "spikes/*",
    "LICENSE",
    "NOTICE",
    ".editorconfig",
    ".claude/*",
    ".github/ISSUE_TEMPLATE/*",
    ".github/actions/agent-setup/*",
    ".github/workflows/*",
    "scripts/agent/*",
    "eval/pipeline/*",
    "eval/diarization/*",
    "eval/stt/*",
]

# Exceptions to the list above: these do reach the app E2E.
INSIDE_APP = [
    ".github/workflows/ci.yml",
    "eval/stt/download.py",  # downloads the clips the app E2E plays
    "eval/stt/metrics.py",  # scores the app E2E's transcripts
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
        # An empty list means the diff could not be read, not that nothing changed.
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
