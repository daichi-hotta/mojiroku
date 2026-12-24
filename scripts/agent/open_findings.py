"""List what the Claude review left open on the agent PRs merged since the last release.

An agent PR may merge with open P2 findings (ADR-0049). They stay as comments on the merged PR, and
this list, read once before each release (docs/operations/release-and-update.md), is where a person
or Claude decides which ones to fix. Only reads. Needs `gh` with a login, Python 3.10+.

Usage: python3 scripts/agent/open_findings.py [<branch to release>]   (default develop; fetches it and main)

The last release is the newest commit on main that changed the app version. main itself is not the
start, because it also gets merges that release nothing, and their findings would drop off unread.
"""

from concurrent.futures import ThreadPoolExecutor
import json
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


def git(*args: str) -> str:
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout.strip()


def last_release() -> tuple[str, str]:
    """The commit on main that released the current version, and that version."""
    # Git shows the oldest commit of a shallow clone as if it had added every file, version included.
    if git("rev-parse", "--is-shallow-repository") == "true":
        sys.exit("The clone is shallow, so the last release cannot be found. Run git fetch --unshallow.")
    config = "src-tauri/tauri.conf.json"
    sha = git("log", "-1", "--no-patch", "--first-parent", "--diff-merges=first-parent", '-G^  "version":', "--format=%H",
              "origin/main", "--", config)
    if not sha:
        sys.exit("No commit on origin/main changes the app version.")
    return sha, json.loads(git("show", f"{sha}:{config}"))["version"]


def main() -> None:
    branch = sys.argv[1] if len(sys.argv) > 1 else "develop"
    # Fetched here, so that a second look does not read the branch as it was at the first one.
    git("fetch", "--quiet", "origin", "+refs/heads/main:refs/remotes/origin/main",
        f"+refs/heads/{branch}:refs/remotes/origin/{branch}")
    head = f"origin/{branch}"
    released, version = last_release()
    log = git("log", "--merges", "--format=%s%x1f%b%x1e", f"{released}..{head}")
    look = gate.Lookups(os.environ.get("GITHUB_REPOSITORY", "daichi-hotta/mojiroku"))

    def read(pr: tuple[int, str]) -> tuple[int, str]:
        number, title = pr
        review_comments = look.review_comments(number)
        found = gate.open_findings(review_comments, gate.review_summary(look.comments(number)))
        return len(found), section(number, title, found, review_comments) if found else ""

    prs = agent_prs(log)
    with ThreadPoolExecutor(8) as pool:
        results = list(pool.map(read, prs))
    print(f"# Open review findings since v{version} ({released[:7]}) on {head}\n")
    print(f"{sum(n for n, _ in results)} open on {sum(1 for n, _ in results if n)} of {len(prs)} merged agent PRs.")
    for _, text in results:
        if text:
            print(f"\n{text}")


if __name__ == "__main__":
    main()
