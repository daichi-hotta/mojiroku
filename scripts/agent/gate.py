"""Decide what the agent workflow does for one GitHub event (Issue #173).

Only text written by trusted people may reach the agent, because mojiroku is public and an issue
body is a prompt. The rules live here, not in workflow expressions, so they are unit tested
(`python3 -m unittest discover -s scripts/agent`). Python 3.10+, standard library only.

Prints `key=value` lines for $GITHUB_OUTPUT: action (none, triage, implement, fix, block, merge,
dry-run), issue, attempt and reason. `gate.py --still-to-fix <issue> <sha>` prints why a queued
fix or block run for that commit has nothing left to do, or an empty line when it has work.
"""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
from typing import Callable

POLICY = json.loads((Path(__file__).resolve().parent / "policy.json").read_text(encoding="utf-8"))
TRUSTED = set(POLICY["trusted_associations"])
WRITERS = set(POLICY["writer_permissions"])
LABELS = POLICY["labels"]
BRANCH = re.compile("^" + re.escape(POLICY["branch_prefix"]) + r"([1-9][0-9]*)$")
# The workflow posts these markers on the issue with GITHUB_TOKEN before Claude starts, so the
# attempt count does not depend on anything Claude writes. Only workflows of this repository can
# post as github-actions[bot].
WORKFLOW_BOT = "github-actions[bot]"
IMPLEMENT_MARK = "<!-- agent:implement -->"
FIX_MARK = "<!-- agent:fix -->"
# The Claude review workflow posts one summary comment per PR as github-actions[bot] and edits it
# for every commit it reviews.
REVIEW_BOT = WORKFLOW_BOT
SUMMARY_MARK = "<!-- claude-review:summary -->"


class Lookups:
    """GitHub reads the gate needs. Tests replace them."""

    def __init__(self, repo: str):
        self.repo = repo

    def _api(self, path: str) -> dict | list:
        out = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True)
        return json.loads(out.stdout)

    def permission(self, user: str) -> str:
        try:
            return self._api(f"repos/{self.repo}/collaborators/{user}/permission")["permission"]
        except subprocess.CalledProcessError:
            return "none"

    def issue(self, number: int) -> dict:
        return self._api(f"repos/{self.repo}/issues/{number}")

    def _pages(self, path: str) -> list:
        found, page = [], 1
        sep = "&" if "?" in path else "?"
        while True:
            batch = self._api(f"{path}{sep}per_page=100&page={page}")
            items = batch.get("check_runs", []) if isinstance(batch, dict) else batch
            found += items
            if len(items) < 100:
                return found
            page += 1

    def comments(self, number: int) -> list[dict]:
        return self._pages(f"repos/{self.repo}/issues/{number}/comments")

    def review_comments(self, number: int) -> list[dict]:
        return self._pages(f"repos/{self.repo}/pulls/{number}/comments")

    def thumbs_up(self, number: int) -> list[dict]:
        return self._pages(f"repos/{self.repo}/issues/{number}/reactions?content=%2B1")


def fix_mark(sha: str) -> str:
    """The marker a fix run posts first; the second line names the commit it fixes."""
    return f"{FIX_MARK}\n<!-- agent:fix-sha {sha} -->"


def fix_started(comments: list[dict], sha: str) -> bool:
    """A fix run already started for this commit since the last implement run.

    CI and the review both report on each commit, so one commit can reach the gate twice. The
    first fix run handles both reports; a second one, or a block for the same commit, waits for
    the first run's push instead.
    """
    started = False
    for comment in comments:
        if comment["user"]["login"] != WORKFLOW_BOT:
            continue
        body = comment.get("body") or ""
        if body.startswith(IMPLEMENT_MARK):
            started = False
        elif body.startswith(fix_mark(sha)):
            started = True
    return started


def fix_attempts(comments: list[dict]) -> int:
    """Fix runs started since the last implement run, counted from the workflow's own markers."""
    count = 0
    for comment in comments:
        if comment["user"]["login"] != WORKFLOW_BOT:
            continue
        body = comment.get("body") or ""
        if body.startswith(IMPLEMENT_MARK):
            count = 0
        elif body.startswith(FIX_MARK):
            count += 1
    return count


def review_is_clean(body: str, sha: str) -> bool:
    """Read only what the review job generates, never Claude's own prose in the same comment.

    The first line starting "Commit `" is the job's count line, written before the prose, and the
    next non-empty line is the job's "Earlier findings still open" line when there is one. The
    job escapes "<!--" in Claude's text, so the unplaced-findings marker can only be its own.
    """
    lines = body.splitlines()
    first = next((i for i, line in enumerate(lines) if line.startswith("Commit `")), None)
    if first is None or lines[first] != f"Commit `{sha[:7]}`: no new findings.":
        return False
    following = next((line for line in lines[first + 1:] if line.strip()), "")
    if following.startswith("Earlier findings still open on this PR:"):
        return False
    return "<!-- claude-review:unplaced " not in body


def review_summary(comments: list[dict]) -> dict | None:
    return next((c for c in comments if c["user"]["login"] == REVIEW_BOT
                 and SUMMARY_MARK in (c.get("body") or "")), None)


def review_findings_open(comments: list[dict], sha: str) -> bool:
    """True when the review summary covers this commit and lists findings (new or still open)."""
    summary = review_summary(comments)
    if summary is None or f"Commit `{sha[:7]}`" not in summary["body"]:
        return False
    return not review_is_clean(summary["body"], sha)


def result(action: str, reason: str, issue: int | None = None, attempt: int = 0) -> dict:
    return {"action": action, "issue": "" if issue is None else str(issue),
            "attempt": str(attempt), "reason": reason}


def issue_problem(issue: dict) -> str | None:
    """Why an issue must not reach the agent, or None when it may."""
    if "pull_request" in issue:
        return "a pull request, not an issue"
    if issue.get("state") != "open":
        return "the issue is closed"
    if issue.get("author_association") not in TRUSTED:
        return f"the author is {issue.get('author_association')}, not a collaborator"
    names = {label["name"] for label in issue.get("labels", [])}
    for key in ("blocked", "needs_device"):
        if LABELS[key] in names:
            return f"the issue has the {LABELS[key]} label"
    return None


def fix_or_block(look: Lookups, number: int, why: str, sha: str) -> dict:
    """CI failures and review findings share one budget of fix attempts per implement run."""
    comments = look.comments(number)
    if sha and fix_started(comments, sha):
        return result("none", f"a fix run for {sha[:7]} already started", number)
    done = fix_attempts(comments)
    if done >= POLICY["max_fix_attempts"]:
        return result("block", f"{why} after {done} fix attempts", number, done)
    return result("fix", why, number, done + 1)


def decide(event_name: str, event: dict, look: Lookups) -> dict:
    if event_name == "issues":
        issue = event["issue"]
        number = issue["number"]
        if problem := issue_problem(issue):
            return result("none", problem, number)
        if event["action"] == "opened":
            if LABELS["auto"] in {label["name"] for label in issue.get("labels", [])}:
                # A collaborator labelled it while opening; the labeled event starts the work.
                return result("none", "labelled at creation; the labeled event handles it", number)
            return result("triage", "new issue from a collaborator", number)
        if event["action"] == "labeled":
            if event.get("label", {}).get("name") != LABELS["auto"]:
                return result("none", "another label", number)
            sender = event["sender"]["login"]
            if look.permission(sender) not in WRITERS:
                return result("none", f"{sender} cannot write to the repository", number)
            return result("implement", f"{LABELS['auto']} added by {sender}", number)
        return result("none", f"issues.{event['action']}")

    if event_name == "workflow_run":
        run = event["workflow_run"]
        match = BRANCH.match(run.get("head_branch") or "")
        if not match:
            return result("none", "not an agent branch")
        if (run.get("head_repository") or {}).get("full_name") != event["repository"]["full_name"]:
            return result("none", "the branch is in a fork")
        name, conclusion = run.get("name"), run.get("conclusion")
        if run.get("event") != "pull_request":
            return result("none", f"{name} {run.get('event')} run")
        number = int(match.group(1))
        if conclusion == "success" and name != "CI":
            # The review job succeeds even when it lists findings. Open findings on the PR's head
            # commit go to the fix job, like a CI failure; anything else goes to the merge gate.
            if problem := issue_problem(look.issue(number)):
                return result("none", problem, number)
            sha = run.get("head_sha") or ""
            prs = [p for p in run.get("pull_requests") or [] if (p.get("head") or {}).get("sha") == sha]
            if sha and prs:
                pr = prs[0]["number"]
                comments = look.comments(pr)
                if review_findings_open(comments, sha):
                    return fix_or_block(look, number, "The Claude review left findings", sha)
                summary = review_summary(comments)
                if (summary is not None and f"Commit `{sha[:7]}`" in summary["body"]
                        and not any(t["user"]["login"] == REVIEW_BOT and t["created_at"] >= summary["updated_at"]
                                    for t in look.thumbs_up(pr))):
                    # No finding, but no 👍 either: writing notes on the PR text or commit messages,
                    # blocked tool calls, or a failed writing check. A fix run cannot change those,
                    # and the merge gate would wait for a 👍 that never comes, so a person is told.
                    return result("block", "The Claude review withheld its 👍 without a code finding "
                                  "(writing notes, blocked tool calls or a failed writing check)", number)
            return result("merge", f"{name} passed on the agent's PR", number)
        if conclusion == "success":
            # CI passed; merge_gate.py checks CI and the review together (Issue #174).
            if problem := issue_problem(look.issue(number)):
                return result("none", problem, number)
            return result("merge", f"{name} passed on the agent's PR", number)
        if name != "CI":
            # A review that failed or timed out still updates the PR's table, so it does not
            # keep saying "waiting"; the gate turns the review row into a fail.
            if conclusion in ("failure", "timed_out") and not issue_problem(look.issue(number)):
                return result("merge", f"{name} ended {conclusion}; report it", number)
            return result("none", f"{name} ended {conclusion}", number)
        if conclusion != "failure":
            return result("none", f"{name} ended {conclusion}", number)
        if problem := issue_problem(look.issue(number)):
            return result("none", problem, number)
        return fix_or_block(look, number, "CI failed", run.get("head_sha") or "")

    if event_name == "workflow_dispatch":
        inputs = event.get("inputs", {})
        number = int(str(inputs["issue"]).strip().lstrip("#"))
        if problem := issue_problem(look.issue(number)):
            return result("none", problem, number)
        if str(inputs.get("dry_run", "true")).lower() == "true":
            return result("dry-run", "manual run without changes", number)
        return result("implement", "manual run", number)

    return result("none", f"event {event_name}")


def still_to_fix(look: Lookups, number: int, sha: str) -> str:
    """Why a queued fix or block for this commit has nothing left to do, or "" when it has."""
    if problem := issue_problem(look.issue(number)):
        return problem
    if fix_started(look.comments(number), sha):
        return f"a fix run for {sha[:7]} already started"
    return ""


def main() -> None:
    if sys.argv[1:2] == ["--still-to-fix"]:
        print(still_to_fix(Lookups(os.environ["GITHUB_REPOSITORY"]), int(sys.argv[2]), sys.argv[3]))
        return
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    decision = decide(os.environ["GITHUB_EVENT_NAME"], event, Lookups(os.environ["GITHUB_REPOSITORY"]))
    for key, value in decision.items():
        print(f"{key}={value}")
    print(f"agent gate: {decision['action']} ({decision['reason']})", file=sys.stderr)


if __name__ == "__main__":
    main()
