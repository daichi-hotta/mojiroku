"""Decide what the agent workflow does for one GitHub event (Issue #173).

Only text written by trusted people may reach the agent, because mojiroku is public and an issue
body is a prompt. The rules live here, not in workflow expressions, so they are unit tested
(`python3 -m unittest discover -s scripts/agent`). Python 3.10+, standard library only.

Prints `key=value` lines for $GITHUB_OUTPUT: action (none, triage, implement, fix, block, merge,
dry-run), issue, attempt and reason. `gate.py --still-to-fix <issue> <sha>` prints why a queued
claim, fix or block run for that commit has nothing left to do, or an empty line when it has
work; `--still-to-fix-claimed` does the same for the fix job, which ignores its own claim, and
`--still-to-block` for the block job, which looks only at the label and live claims.
`--recheck-commit <issue> <sha>` prints the gate's action and reason for the commit again, on two
lines, for a fix run that found nothing to fix.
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
# What the review job itself writes around Claude's text. It escapes "<!--" in that text.
FINDING_MARK = "<!-- claude-review:finding -->"
RESOLVED_MARK = "<!-- claude-review:resolved"
UNPLACED_MARK = "<!-- claude-review:unplaced "
FINDING_TITLE = re.compile(r"^\*\*\S+ (P[0-2]) · (.*)\*\*$")
NEW_FINDINGS = re.compile(r"^Commit `[0-9a-f]{7}`: (\d+) new finding\(s\) \(P0 (\d+) · P1 (\d+) · P2 \d+\)\.$")
STILL_OPEN = re.compile(r"^Earlier findings still open on this PR: (\d+)\.$")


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
            items = (batch.get("check_runs") or batch.get("workflow_runs") or []) if isinstance(batch, dict) else batch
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

    def run_live(self, run_id: int) -> bool:
        """Whether the fix job that a claim in run `run_id` handed the commit to may still start.

        The current run's own claim is from an earlier attempt of this run (a re-run keeps the
        run id), so it is not live. Otherwise the run's fix job decides; while that job is not
        listed yet, the run's own status stands in.
        """
        return str(run_id) != os.environ.get("GITHUB_RUN_ID") and self.fix_job_live(run_id)

    def fix_job_live(self, run_id: int) -> bool:
        """The same for any run, the current one included."""
        jobs = self._api(f"repos/{self.repo}/actions/runs/{run_id}/jobs?filter=latest&per_page=100")
        fix = [j for j in jobs.get("jobs", []) if j.get("name") == "fix"]
        if fix:
            return fix[0].get("status") != "completed"
        return self._api(f"repos/{self.repo}/actions/runs/{run_id}").get("status") not in ("completed", None)

    def open_prs(self, branch: str) -> list[dict]:
        owner = self.repo.split("/")[0]
        return self._api(f"repos/{self.repo}/pulls?head={owner}:{branch}&state=open&per_page=100")

    def workflow_runs(self, sha: str) -> list[dict]:
        return self._pages(f"repos/{self.repo}/actions/runs?head_sha={sha}&event=pull_request")


def fix_mark(sha: str) -> str:
    """The marker a fix run posts first; the second line names the commit it fixes."""
    return f"{FIX_MARK}\n<!-- agent:fix-sha {sha} -->"


CLAIM_RE = re.compile(r"<!-- agent:fix-claim ([0-9a-f]+) run (\d+) -->")


def claim_mark(sha: str, run_id: int | str) -> str:
    """The marker the claim job posts when it hands this commit to the fix job of its run."""
    return f"<!-- agent:fix-claim {sha} run {run_id} -->"


def fix_started(comments: list[dict], sha: str, claims: bool = True, live=None, fixes: bool = True) -> bool:
    """A fix run already started (or, with claims, was handed) this commit since the last implement run.

    CI and the review both report on each commit, and either can be re-run, so one commit can
    reach the gate more than once. The first claim wins; a second fix or a block for the same
    commit waits for that run's push instead. The fix job itself checks without claims, since
    its own claim is already there. With `live` (run id → still running), a claim whose run
    ended without posting the fix marker (cancelled while waiting, or a setup step failed) no
    longer holds the commit, so a re-run of CI or the review can retry.
    """
    started = False
    for comment in comments:
        if comment["user"]["login"] != WORKFLOW_BOT:
            continue
        body = comment.get("body") or ""
        claim = CLAIM_RE.match(body)
        if body.startswith(IMPLEMENT_MARK):
            started = False
        elif fixes and body.startswith(fix_mark(sha)):
            started = True
        elif claims and claim and claim.group(1) == sha and (live is None or live(int(claim.group(2)))):
            started = True
    return started


def fix_running(comments: list[dict], live: Callable[[int], bool]) -> bool:
    """A fix job of this issue has not ended yet, so it may still push to the branch.

    Whatever its commit: it reads the head only when it starts, and the branch may move after that.
    """
    claims = (CLAIM_RE.match(c.get("body") or "") for c in comments if c["user"]["login"] == WORKFLOW_BOT)
    return any(live(int(claim.group(2))) for claim in claims if claim)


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


def open_findings(review_comments: list[dict], summary: dict | None) -> list[dict]:
    """Every finding of the Claude review that is still open on a PR.

    Most are review comments, which the review job marks once they are fixed. Those it could not
    place on the diff are JSON in the summary. A severity that cannot be read becomes "?", so it
    never passes as a P2.
    """
    found = []
    for comment in review_comments:
        body = comment.get("body") or ""
        if comment["user"]["login"] != REVIEW_BOT or FINDING_MARK not in body or RESOLVED_MARK in body:
            continue
        title = FINDING_TITLE.match(body.splitlines()[0])
        found.append({"id": comment.get("id"), "severity": title.group(1) if title else "?",
                      "title": title.group(2) if title else body.splitlines()[0],
                      "path": comment.get("path"), "url": comment.get("html_url"),
                      "line": comment.get("line") or comment.get("original_line")})
    body = (summary or {}).get("body") or ""
    if UNPLACED_MARK in body:
        try:
            unplaced = json.loads(body.rsplit(UNPLACED_MARK, 1)[1].split(" -->", 1)[0])
        except ValueError:
            unplaced = [{"title": "findings in the summary that could not be read"}]
        found += [{"id": None, "severity": f.get("severity", "?"), "title": f.get("title"),
                   "path": f.get("path"), "url": summary.get("html_url"), "line": f.get("line")}
                  for f in unplaced]
    return found


def only_p2_open(review_comments: list[dict], summary: dict, sha: str) -> bool:
    """True when the review of this commit leaves P2 findings and nothing above them.

    A P2 does not stop an agent PR (ADR-0049), provided that review_is_complete. Anything unclear
    returns False, so it is treated like a P0 or P1: a severity or count this cannot read, or
    fewer findings than the summary counts.
    """
    lines = summary["body"].splitlines()
    first = next((i for i, line in enumerate(lines) if line.startswith("Commit `")), None)
    if first is None or not lines[first].startswith(f"Commit `{sha[:7]}`: "):
        return False
    counted = 0
    if new := NEW_FINDINGS.match(lines[first]):
        if new.group(2) != "0" or new.group(3) != "0":
            return False
        counted = int(new.group(1))
    elif lines[first] != f"Commit `{sha[:7]}`: no new findings.":
        return False
    if earlier := STILL_OPEN.match(next((line for line in lines[first + 1:] if line.strip()), "")):
        counted += int(earlier.group(1))
    found = open_findings(review_comments, summary)
    return bool(found) and len(found) >= counted and all(f["severity"] == "P2" for f in found)


def review_is_complete(summary: dict) -> bool:
    """No tool call was blocked, by the job's own last line; otherwise parts may be missing."""
    return bool(re.search(r"· blocked tool calls: 0\b", summary["body"].splitlines()[-1]))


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


def after_ci_and_review(look: Lookups, number: int, run: dict) -> dict:
    """Decide once both CI and the Claude review have finished on the commit of this run.

    Whichever finishes first only refreshes the merge gate's table. The second one sees both
    results, so one fix run gets the failed CI logs and the open findings together. CI failures
    and review findings share one budget of fix attempts per implement run.
    """
    name, sha = run.get("name"), run.get("head_sha") or ""
    latest = {name: run}
    for other in look.workflow_runs(sha):
        # A fork can push the same commit to a branch of the same name; its runs do not count.
        if other.get("head_branch") == run.get("head_branch") and other.get("event") == "pull_request" \
                and (other.get("head_repository") or {}).get("full_name") == look.repo \
                and other.get("name") in ("CI", "Claude Code Review"):
            if other["name"] not in latest or other["run_number"] > latest[other["name"]].get("run_number", 0):
                latest[other["name"]] = other
    if latest[name] is not run:
        # A newer run of the same check (the review re-started by ready-for-review, say) decides.
        return result("merge", f"a newer {name} run on {sha[:7]} decides", number)
    ci, review = latest.get("CI"), latest.get("Claude Code Review")
    if not ci or not review or ci.get("status") != "completed" or review.get("status") != "completed":
        return result("merge", f"{name} finished; the other check on {sha[:7]} is still running", number)
    prs = [p["number"] for p in run.get("pull_requests") or [] if (p.get("head") or {}).get("sha") == sha]
    if not prs:
        # GitHub sometimes leaves pull_requests empty; without the PR, open findings and a
        # missing 👍 would read as nothing to do. Find it by branch, as the fix job does.
        prs = [p["number"] for p in look.open_prs(run.get("head_branch") or "")
               if (p.get("base") or {}).get("ref") == "develop" and (p.get("head") or {}).get("sha") == sha]
    comments = look.comments(prs[0]) if prs else []
    summary = review_summary(comments)
    findings = review.get("conclusion") == "success" and review_findings_open(comments, sha)
    # A P2 stays on the PR and does not cost another round of CI (ADR-0049). When CI failed too,
    # the fix run still gets it along with the logs.
    p2_only = findings and only_p2_open(look.review_comments(prs[0]), summary, sha)
    causes = []
    if ci.get("conclusion") == "failure":
        causes.append("CI failed")
    if findings and not p2_only:
        causes.append("the Claude review left findings")
    if causes:
        why = " and ".join(causes)
        why = why[0].upper() + why[1:]
        marks = look.comments(number)
        if fix_started(marks, sha, live=look.run_live):
            return result("merge", f"a fix run for {sha[:7]} already started", number)
        done = fix_attempts(marks)
        if done >= POLICY["max_fix_attempts"]:
            return result("block", f"{why} after {done} fix attempts", number, done)
        return result("fix", why, number, done + 1)
    # A newer run of either check has already been ruled out, so a cancelled run here was not
    # replaced: it hit its time limit (GitHub can report that as cancelled) or a person stopped it.
    if ci.get("conclusion") not in ("success", "failure", "skipped"):
        # Timed out, failed to start, or similar: no failed job log for a fix run to read, and
        # nothing else will start the gate again on this commit.
        return result("block", f"CI ended {ci.get('conclusion')} on {sha[:7]}", number)
    if review.get("conclusion") not in ("success", "skipped"):
        # The review failed or timed out on a green commit: the merge gate would wait for it, and
        # nothing else starts the gate again. A person re-runs the review.
        return result("block", f"The Claude review ended {review.get('conclusion')} on {sha[:7]}; "
                      "re-run it after removing agent:blocked", number)
    if p2_only and not review_is_complete(summary):
        # A fix run cannot change what blocked the calls, and it may leave every P2 as it is.
        return result("block", "The Claude review left only P2 findings, but it had blocked tool calls "
                      "(see its summary), so parts of it may be missing. Remove agent:blocked and "
                      "re-run the review", number)
    if p2_only:
        return result("merge", f"the Claude review left only P2 findings on {sha[:7]}", number)
    if (ci.get("conclusion") == "success" and review.get("conclusion") == "success" and prs
            and summary is not None and f"Commit `{sha[:7]}`" in summary["body"]
            and not any(t["user"]["login"] == REVIEW_BOT and t["created_at"] >= summary["updated_at"]
                        for t in look.thumbs_up(prs[0]))):
        # No finding, but no 👍 either. A fix run cannot change what withholds it, and the merge
        # gate would wait for a 👍 that never comes, so a person is told.
        return result("block", "The Claude review found nothing in the code but gave no 👍: it had "
                      "blocked tool calls (see its summary) "
                      "or could not add the 👍, in which case remove agent:blocked and re-run the review", number)
    return result("merge", f"{name} ended {run.get('conclusion')} on the agent's PR", number)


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
        if run.get("event") != "pull_request":
            return result("none", f"{run.get('name')} {run.get('event')} run")
        number = int(match.group(1))
        if problem := issue_problem(look.issue(number)):
            return result("none", problem, number)
        # Every ending goes on, also a cancelled or failed run: it may be the second check to
        # finish, and what the first one found still needs a fix or a person.
        return after_ci_and_review(look, number, run)

    if event_name == "workflow_dispatch":
        inputs = event.get("inputs", {})
        number = int(str(inputs["issue"]).strip().lstrip("#"))
        if problem := issue_problem(look.issue(number)):
            return result("none", problem, number)
        if str(inputs.get("dry_run", "true")).lower() == "true":
            return result("dry-run", "manual run without changes", number)
        return result("implement", "manual run", number)

    return result("none", f"event {event_name}")


def still_to_fix(look: Lookups, number: int, sha: str, claims: bool = True, fixes: bool = True) -> str:
    """Why a queued claim, fix or block for this commit has nothing left to do, or "" when it has.

    A block checks only live claims (fixes=False): a fix run that already ended on this commit
    does not make a later reason to block (a failed re-run of the review, say) go away.
    """
    if problem := issue_problem(look.issue(number)):
        return problem
    if fix_started(look.comments(number), sha, claims, live=look.run_live, fixes=fixes):
        return f"a fix run for {sha[:7]} already started"
    return ""


def recheck_commit(look: Lookups, number: int, sha: str) -> dict:
    """The gate's decision for a commit, made again by a fix run that found nothing to fix.

    A re-run that finished while this run's claim was live had its block dropped, so the fix run
    decides again: merge (nothing to do), block (with the gate's reason) or fix (the gate still
    sees a cause the fix run could not read).
    """
    if problem := issue_problem(look.issue(number)):
        return result("none", problem, number)
    runs = [r for r in look.workflow_runs(sha) if r.get("name") == "CI" and r.get("event") == "pull_request"
            and r.get("head_branch") == f"agent/issue-{number}"
            and (r.get("head_repository") or {}).get("full_name") == look.repo]
    if not runs:
        return result("none", f"no CI run on {sha[:7]}", number)
    return after_ci_and_review(look, number, max(runs, key=lambda r: r.get("run_number", 0)))


def main() -> None:
    if sys.argv[1:2] == ["--recheck-commit"]:
        decision = recheck_commit(Lookups(os.environ["GITHUB_REPOSITORY"]), int(sys.argv[2]), sys.argv[3])
        print(f"{decision['action']}\n{decision['reason']}")
        return
    if sys.argv[1:2] in (["--still-to-fix"], ["--still-to-fix-claimed"], ["--still-to-block"]):
        mode = sys.argv[1]
        print(still_to_fix(Lookups(os.environ["GITHUB_REPOSITORY"]), int(sys.argv[2]), sys.argv[3],
                           claims=mode != "--still-to-fix-claimed", fixes=mode != "--still-to-block"))
        return
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    decision = decide(os.environ["GITHUB_EVENT_NAME"], event, Lookups(os.environ["GITHUB_REPOSITORY"]))
    for key, value in decision.items():
        print(f"{key}={value}")
    print(f"agent gate: {decision['action']} ({decision['reason']})", file=sys.stderr)


if __name__ == "__main__":
    main()
