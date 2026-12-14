"""Write the only issue text the agent reads: the body and collaborators' comments (Issue #173).

Comments by anyone else, bots included, are dropped and counted, so an outsider's comment on a
collaborator's issue cannot steer the agent. HTML comments are removed because they are hidden
on github.com, so a reviewer would not see them. Python 3.10+, standard library only.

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
HIDDEN = re.compile(r"<!--.*?-->", re.DOTALL)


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
        HIDDEN.sub("", issue.get("body") or "").strip(),
    ]
    for comment in kept:
        parts += ["", f"## Comment by {comment['user']['login']} ({comment['created_at']})", "",
                  HIDDEN.sub("", comment.get("body") or "").strip()]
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
