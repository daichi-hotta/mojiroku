"""Check an agent branch against scripts/agent/policy.json (Issue #173, reused by #174).

The prompts tell Claude about the protected paths and the size limit; this check makes them
hold. It fails when the branch changes a protected path (either side of a rename counts), a
binary file, or more lines than max_changed_lines (added plus deleted). Python 3.10+, standard
library only.

Usage: check_diff.py <base-ref> <head-ref>   (run inside the repository)
"""

import fnmatch
import json
from pathlib import Path
import subprocess
import sys

POLICY = json.loads((Path(__file__).resolve().parent / "policy.json").read_text(encoding="utf-8"))


def matches(path: str, pattern: str) -> bool:
    """`dir/` matches everything under dir, other entries match one file. A leading `**/` matches
    at any depth, as the review workflow does for rules files (CLAUDE.md, .claude/, .mcp.json).
    `*` and `?` are shell wildcards (`tauri.*.conf.json*`); `*` may also cross a `/`, which only
    protects more."""
    if pattern.startswith("**/"):
        rest = pattern[3:]
        return matches(path, rest) or any(matches(path[i + 1:], rest)
                                          for i, c in enumerate(path) if c == "/")
    if "*" in pattern or "?" in pattern:
        return fnmatch.fnmatchcase(path, pattern)
    return path == pattern or (pattern.endswith("/") and path.startswith(pattern))


def is_protected(path: str, protected: list[str]) -> bool:
    # Case-insensitive: on macOS's default file system claude.md is CLAUDE.md.
    return any(matches(path.lower(), p.lower()) for p in protected)


def problems(numstat: str, policy: dict = POLICY) -> list[str]:
    """`numstat` is the output of `git diff --numstat -z -M`."""
    fields = numstat.split("\0")
    found, total, i = [], 0, 0
    while i < len(fields) and fields[i]:
        added, deleted, path = fields[i].split("\t", 2)
        i += 1
        paths = [path]
        if path == "":  # a rename: the old and new paths follow as their own fields
            paths = [fields[i], fields[i + 1]]
            i += 2
        if added == "-":  # git prints no line counts for a binary file
            found.append(f"changes the binary file {paths[-1]}")
        total += sum(int(n) for n in (added, deleted) if n != "-")
        for p in paths:
            if is_protected(p, policy["protected_paths"]):
                found.append(f"changes the protected path {p}")
    if total > policy["max_changed_lines"]:
        found.append(f"changes {total} lines; the limit is {policy['max_changed_lines']}")
    return found


def main() -> None:
    base, head = sys.argv[1], sys.argv[2]
    numstat = subprocess.run(["git", "diff", "--numstat", "-z", "-M", f"{base}...{head}"],
                             check=True, capture_output=True, text=True).stdout
    found = problems(numstat)
    for problem in found:
        print(f"- The branch {problem}.")
    sys.exit(1 if found else 0)


if __name__ == "__main__":
    main()
