"""Decide what the agent workflow does for one GitHub event (Issue #173).

Only text written by trusted people may reach the agent, because mojiroku is public and an issue
body is a prompt. The rules live here, not in workflow expressions, so they are unit tested
(`python3 -m unittest discover -s scripts/agent`). Python 3.10+, standard library only.

Prints `key=value` lines for $GITHUB_OUTPUT: action (none, triage, implement, fix, block,
dry-run), issue, attempt and reason.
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
FIX_MARK = re.compile(r"^\[agent-fix \d+/\d+\]", re.MULTILINE)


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

    def fix_attempts(self, branch: str, base: str) -> int:
        data = self._api(f"repos/{self.repo}/compare/{base}...{branch}")
        return sum(1 for c in data.get("commits", []) if FIX_MARK.search(c["commit"]["message"]))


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
        if run.get("head_repository", {}).get("full_name") != event["repository"]["full_name"]:
            return result("none", "the branch is in a fork")
        if run.get("event") != "pull_request" or run.get("conclusion") != "failure":
            return result("none", f"CI {run.get('event')} run ended {run.get('conclusion')}")
        number = int(match.group(1))
        if problem := issue_problem(look.issue(number)):
            return result("none", problem, number)
        done = look.fix_attempts(run["head_branch"], "develop")
        if done >= POLICY["max_fix_attempts"]:
            return result("block", f"CI still fails after {done} fix attempts", number, done)
        return result("fix", "CI failed on the agent's PR", number, done + 1)

    if event_name == "workflow_dispatch":
        inputs = event.get("inputs", {})
        number = int(inputs["issue"])
        if problem := issue_problem(look.issue(number)):
            return result("none", problem, number)
        if str(inputs.get("dry_run", "true")).lower() == "true":
            return result("dry-run", "manual run without changes", number)
        return result("implement", "manual run", number)

    return result("none", f"event {event_name}")


def main() -> None:
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    decision = decide(os.environ["GITHUB_EVENT_NAME"], event, Lookups(os.environ["GITHUB_REPOSITORY"]))
    for key, value in decision.items():
        print(f"{key}={value}")
    print(f"agent gate: {decision['action']} ({decision['reason']})", file=sys.stderr)


if __name__ == "__main__":
    main()
