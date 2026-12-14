"""Write the only issue text the agent reads: the body and collaborators' comments (Issue #173).

Comments by anyone else, bots included, are dropped and counted, so an outsider's comment on a
collaborator's issue cannot steer the agent. HTML comments are removed because github.com hides
them, so a person reading the issue would not see them. An unclosed `<!--` hides the rest of
the text there, so the rest is dropped too. Comment markers inside code spans and fences are
visible on github.com and stay. Python 3.10+, standard library only.

Usage: context.py <issue-number> <out.md>   (needs GITHUB_REPOSITORY and an authenticated gh)
"""

import json
from pathlib import Path
import re
import subprocess
import sys
import os

POLICY = json.loads((Path(__file__).resolve().parent / "policy.json").read_text(encoding="utf-8"))
TRUSTED = set(POLICY["trusted_associations"])
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})")
CODE_SPAN = re.compile(r"(`+)(?:.|\n)*?(?<!`)\1(?!`)")


def strip_hidden(text: str) -> str:
    """Remove what github.com hides: HTML comments outside code, and all text after an unclosed one."""
    # Cut the text into code (kept as is) and prose (comments removed), in order.
    pieces: list[tuple[bool, str]] = []
    prose: list[str] = []
    fence: str | None = None
    for line in text.splitlines(keepends=True):
        mark = FENCE.match(line)
        if fence is None and mark:
            pieces.append((False, "".join(prose)))
            prose = []
            fence = mark.group(1)[0] * len(mark.group(1))
            pieces.append((True, line))
        elif fence is not None:
            pieces.append((True, line))
            if mark and mark.group(1).startswith(fence):
                fence = None
        else:
            prose.append(line)
    pieces.append((False, "".join(prose)))

    out: list[str] = []
    for is_code, chunk in pieces:
        if is_code:
            out.append(chunk)
            continue
        pos = 0
        while pos < len(chunk):
            start = chunk.find("<!--", pos)
            span = CODE_SPAN.search(chunk, pos)
            if span and (start == -1 or span.start() < start):
                out.append(chunk[pos:span.end()])
                pos = span.end()
                continue
            if start == -1:
                out.append(chunk[pos:])
                break
            out.append(chunk[pos:start])
            end = chunk.find("-->", start + 4)
            if end == -1:
                return "".join(out)  # an unclosed comment hides everything after it
            pos = end + 3
    return "".join(out)


def api(path: str) -> list | dict:
    out = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True)
    return json.loads(out.stdout)


def comments(repo: str, number: int) -> list[dict]:
    found, page = [], 1
    while True:
        batch = api(f"repos/{repo}/issues/{number}/comments?per_page=100&page={page}")
        found += batch
        if len(batch) < 100:
            return found
        page += 1


def render(issue: dict, all_comments: list[dict]) -> str:
    if issue.get("author_association") not in TRUSTED:
        raise SystemExit(f"issue #{issue['number']} is not by a collaborator")
    kept = [c for c in all_comments
            if c.get("author_association") in TRUSTED and c["user"].get("type") != "Bot"]
    parts = [
        f"# Issue #{issue['number']}: {issue['title']}",
        "",
        f"Author: {issue['user']['login']} ({issue['author_association']})",
        "",
        strip_hidden(issue.get("body") or "").strip(),
    ]
    for comment in kept:
        parts += ["", f"## Comment by {comment['user']['login']} ({comment['created_at']})", "",
                  strip_hidden(comment.get("body") or "").strip()]
    dropped = len(all_comments) - len(kept)
    if dropped:
        parts += ["", f"({dropped} comments by non-collaborators or bots were left out.)"]
    return "\n".join(parts) + "\n"


def main() -> None:
    number, out = int(sys.argv[1]), Path(sys.argv[2])
    repo = os.environ["GITHUB_REPOSITORY"]
    out.write_text(render(api(f"repos/{repo}/issues/{number}"), comments(repo, number)),
                   encoding="utf-8")
    print(out)


if __name__ == "__main__":
    main()
