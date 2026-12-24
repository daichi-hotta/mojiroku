"""List what the Claude review left open on the agent PRs the next release would ship.

An agent PR may merge with open P2 findings (ADR-0049). They stay as comments on the merged PR, and
this list, read once before each release (docs/operations/release-and-update.md), is where a person
or Claude decides which ones to fix. Only reads. Needs `gh` with a login, Python 3.10+.

Usage: git fetch origin main develop
       python3 scripts/agent/open_findings.py [<git range>]   (default origin/main..origin/develop)
"""

from concurrent.futures import ThreadPoolExecutor
import os
import re
import subprocess
import sys

import gate

MERGE_SUBJECT = re.compile(r"^Merge pull request #(\d+) from [^/\s]+/(\S+)$")


def agent_prs(log: str) -> list[tuple[int, str]]:
    """The number and title of each merged agent PR in `git log --format=%s%x1f%b%x1e` output."""
    found = []
    for entry in log.split("\x1e"):
        subject, _, body = entry.strip().partition("\x1f")
        match = MERGE_SUBJECT.match(subject)
        if match and gate.BRANCH.match(match.group(2)):
            found.append((int(match.group(1)), (body.strip().splitlines() or [""])[0]))
    return found


def section(number: int, title: str, findings: list[dict], review_comments: list[dict]) -> str:
    """One PR as Markdown. A finding someone replied to says so: the reply may already settle it."""
    answered = {c["in_reply_to_id"] for c in review_comments if c.get("in_reply_to_id")}
    lines = [f"## #{number} {title}", ""]
    for f in sorted(findings, key=lambda f: f["severity"]):
        where = f"`{f['path']}:{f['line']}`" if f["line"] else f"`{f['path']}`"
        reply = " (has a reply)" if f["id"] in answered else ""
        lines.append(f"- {f['severity']} {where} {f['title']}{reply} {f['url']}")
    return "\n".join(lines)


def main() -> None:
    span = sys.argv[1] if len(sys.argv) > 1 else "origin/main..origin/develop"
    log = subprocess.run(["git", "log", "--merges", "--format=%s%x1f%b%x1e", span],
                         check=True, capture_output=True, text=True).stdout
    look = gate.Lookups(os.environ.get("GITHUB_REPOSITORY", "daichi-hotta/mojiroku"))

    def read(pr: tuple[int, str]) -> tuple[int, str]:
        number, title = pr
        review_comments = look.review_comments(number)
        found = gate.open_findings(review_comments, gate.review_summary(look.comments(number)))
        return len(found), section(number, title, found, review_comments) if found else ""

    prs = agent_prs(log)
    with ThreadPoolExecutor(8) as pool:
        results = list(pool.map(read, prs))
    print(f"# Open review findings in {span}\n")
    print(f"{sum(n for n, _ in results)} open on {sum(1 for n, _ in results if n)} of {len(prs)} merged agent PRs.")
    for _, text in results:
        if text:
            print(f"\n{text}")


if __name__ == "__main__":
    main()
