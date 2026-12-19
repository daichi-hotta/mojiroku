#!/usr/bin/env python3
"""Decide how much of the app E2E (eval/app/run.py) a CI run needs.

The `macos` job in ci.yml runs the real app on a hosted Mac. The microphone part takes
about 15 minutes and the meeting part about 13 more, so a PR that cannot change what the
app records skips one or both. The job itself always runs and reports success or failure,
so required checks and the agent's merge gate (ADR-0049) never wait on a skipped check.

    full  microphone and meeting: any push or manual run, and PRs that touch the app's
          native code, its build, the E2E itself or this decision
    mic   microphone only: PRs that change other files, such as the frontend
    none  no app E2E: PRs that change only documentation

Reads changed paths, one per line, on stdin. Writes `scope=<value>` to the file named by
GITHUB_OUTPUT when set, and prints the scope and the reason.
"""

from __future__ import annotations

import fnmatch
import os
import sys

# Changes here can alter recording, transcription or the meeting tracks.
FULL = [
    "src-tauri/*",
    "crates/*",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain",
    "rust-toolchain.toml",
    ".cargo/*",
    "package.json",
    "package-lock.json",
    "eval/app/*",
    "eval/stt/download.py",
    "scripts/build-sidecar.sh",
    "scripts/ci/*",
    ".github/workflows/ci.yml",
]

# Changes here never reach the app bundle.
DOCS = [
    "*.md",
    "docs/*",
    "landing/*",
    "LICENSE",
    "NOTICE",
]


def matches(path: str, patterns: list[str]) -> bool:
    return any(fnmatch.fnmatchcase(path, p) for p in patterns)


def decide(event: str, paths: list[str]) -> tuple[str, str]:
    if event != "pull_request":
        return "full", f"{event or 'unknown'} event"
    paths = [p.strip() for p in paths if p.strip()]
    if not paths:
        # An empty list means the diff could not be read, not that nothing changed.
        return "full", "no changed files found"
    full = [p for p in paths if matches(p, FULL) and not matches(p, DOCS)]
    if full:
        return "full", f"changes {full[0]}" + (f" and {len(full) - 1} more" if len(full) > 1 else "")
    other = [p for p in paths if not matches(p, DOCS)]
    if other:
        return "mic", f"changes {other[0]}" + (f" and {len(other) - 1} more" if len(other) > 1 else "")
    return "none", "documentation only"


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
