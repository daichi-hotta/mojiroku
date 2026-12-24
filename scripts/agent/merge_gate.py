"""Decide whether an agent PR may merge into develop without a person (Issue #174).

The agent workflow runs this after CI or the Claude review finishes on an agent/issue-N branch.
Each row of the policy (ADR-0049) gives ok, wait or fail. The PR merges only when every row is
ok; a wait means a check or the review of the head commit has not finished yet, and a fail needs
a person. Python 3.10+, standard library only. Unit tests: test_agent.py.

Usage: merge_gate.py [--leave-p2] <report-dir>   (run inside the repository, with develop as origin/develop)
       merge_gate.py --recheck <pr> <head-sha>   (exit 0 when the PR may still merge)

The first form checks every open agent PR. For each it writes <report-dir>/<pr>.md (the new
report) and <pr>.old (the current report comment) and prints one line:
`<pr> <issue> <head-sha> <decision> <comment>`, where decision is merge, wait or fail and
comment is the report comment's id, `-` for none yet, or `?` when it could not be read.

--leave-p2 lets a PR merge with open P2 findings. This file comes from develop but agent.yml and
gate.py run from main, so agent.yml passes the flag to say that its gate.py starts no fix run for
a P2. Without it, a copy on main from before that rule would fix and merge the same PR at once.
"""

import json
import os
from pathlib import Path
import subprocess
import sys

import check_diff
import gate

POLICY = gate.POLICY
MERGE = POLICY["merge"]
REVIEW_BOT = gate.REVIEW_BOT
SUMMARY_MARK = gate.SUMMARY_MARK
REPORT_MARK = "<!-- agent:merge-gate -->"

OK, WAIT, FAIL = "ok", "wait", "fail"


class Lookups(gate.Lookups):
    def open_prs(self, branch: str) -> list[dict]:
        owner = self.repo.split("/")[0]
        return self._pages(f"repos/{self.repo}/pulls?head={owner}:{branch}&state=open")

    def check_runs(self, sha: str) -> list[dict]:
        return self._pages(f"repos/{self.repo}/commits/{sha}/check-runs")



def latest_runs(runs: list[dict]) -> dict[str, dict]:
    """The newest check run of each name; a re-run replaces the earlier result."""
    newest: dict[str, dict] = {}
    for run in runs:
        name = run["name"]
        if name not in newest or run["id"] > newest[name]["id"]:
            newest[name] = run
    return newest


def check_rows(runs: list[dict]) -> list[tuple[str, str, str]]:
    newest = latest_runs(runs)
    rows = []
    for name in MERGE["required_checks"]:
        run = newest.get(name)
        if run is None or run.get("status") != "completed":
            rows.append((f"Check {name}", WAIT, "not finished"))
        elif run.get("conclusion") != "success":
            # A skipped review (skip-review label) is not a review, so only success counts.
            rows.append((f"Check {name}", FAIL, f"ended {run.get('conclusion')}"))
        else:
            rows.append((f"Check {name}", OK, "passed"))
    return rows


review_is_clean = gate.review_is_clean


def review_row(sha: str, comments: list[dict], thumbs: list[dict], runs: list[dict],
               review_comments: list[dict], leave_p2: bool) -> tuple[str, str, str]:
    """No open P0 or P1 finding from a complete Claude review of the head commit.

    The review job writes its summary and then, only when this commit was reviewed in full and
    nothing is open (no P0, P1 or P2 finding, no writing note, no blocked tool call), puts a 👍 on
    the PR. A 👍 from an earlier commit stays if removing it failed, so only a 👍 added after the
    summary was last written counts. A summary that lists findings passes only when all of them
    are P2 and no tool call was blocked, whatever the 👍.
    """
    review = latest_runs(runs).get("review")
    if review is None or review.get("status") != "completed":
        return ("Claude review", WAIT, "the review is running")
    if review.get("conclusion") != "success":
        return ("Claude review", FAIL, f"the review ended {review.get('conclusion')}")
    summary = gate.review_summary(comments)
    if summary is None or f"Commit `{sha[:7]}`" not in summary["body"]:
        return ("Claude review", WAIT, f"no review of {sha[:7]} yet")
    if not review_is_clean(summary["body"], sha):
        if leave_p2 and gate.only_p2_open(review_comments, summary, sha):
            if not gate.review_is_complete(summary):
                return ("Claude review", FAIL, "only P2 findings are open, but the review had blocked tool calls")
            left = len(gate.open_findings(review_comments, summary))
            return ("Claude review", OK, f"{left} open, all P2; they stay on this PR for the check before the next release")
        return ("Claude review", FAIL, "findings are open")
    if not any(t["user"]["login"] == REVIEW_BOT and t["created_at"] >= summary["updated_at"] for t in thumbs):
        return ("Claude review", FAIL, "no 👍 from the review of this commit (notes or blocked tools)")
    return ("Claude review", OK, "nothing open")


def pr_rows(pr: dict, issue: dict, repo: str, fixing: bool) -> list[tuple[str, str, str]]:
    """The rows that can change at any moment; the workflow checks them again before merging."""
    rows = []
    base = pr["base"]["ref"]
    rows.append(("Base branch", OK if base == MERGE["base"] else FAIL, base))
    same_repo = (pr["head"].get("repo") or {}).get("full_name") == repo
    author = pr["user"]["login"]
    rows.append(("Opened by the agent", OK if same_repo and author in MERGE["agent_logins"] else FAIL,
                 f"{author}{'' if same_repo else ' from a fork'}"))
    rows.append(("Ready for review", FAIL if pr.get("draft") else OK, "draft" if pr.get("draft") else "yes"))
    problem = gate.issue_problem(issue)
    rows.append((f"Issue #{issue['number']}", FAIL if problem else OK, problem or "open, from a collaborator"))
    stop = {gate.LABELS["needs_device"], gate.LABELS["blocked"]} & {l["name"] for l in pr.get("labels", [])}
    rows.append(("PR labels", FAIL if stop else OK, ", ".join(sorted(stop)) or "none that stop a merge"))
    # CI can pass on a re-run while the fix run for its first failure still works. A merge would
    # delete the branch, and the fix would then be pushed to a new branch without a PR.
    rows.append(("Fix run", WAIT if fixing else OK,
                 "one is working on this commit; if it ends without a push, re-run CI or the review"
                 if fixing else "none on this commit"))
    return rows


def evaluate(pr: dict, issue: dict, sha: str, runs: list[dict], comments: list[dict],
             thumbs: list[dict], numstat: str, repo: str, up_to_date: bool,
             review_comments: list[dict], leave_p2: bool, fixing: bool) -> list[tuple[str, str, str]]:
    rows = pr_rows(pr, issue, repo, fixing)
    # CI tests the PR merged with develop as it was then. A branch that contains the current develop
    # merges to exactly what CI tested; otherwise the merge would combine untested commits.
    rows.append(("Up to date with develop", OK if up_to_date else FAIL,
                 "contains develop" if up_to_date else
                 "develop moved; press Update branch, which re-runs CI, the review and this gate"))
    policy = {**POLICY, "protected_paths": POLICY["protected_paths"] + MERGE["extra_protected_paths"]}
    found = check_diff.problems(numstat, policy)
    shown = "; ".join(found[:3]) + (f"; and {len(found) - 3} more" if len(found) > 3 else "")
    rows.append(("Size and files", FAIL if found else OK, shown or "within policy.json"))
    rows += check_rows(runs)
    rows.append(review_row(sha, comments, thumbs, runs, review_comments, leave_p2))
    return rows


def decision(rows: list[tuple[str, str, str]]) -> str:
    states = {state for _, state, _ in rows}
    return FAIL if FAIL in states else WAIT if WAIT in states else "merge"


def report(rows: list[tuple[str, str, str]], sha: str, verdict: str) -> str:
    head = {
        "merge": f"every rule holds for `{sha[:7]}`.",
        WAIT: f"waiting for `{sha[:7]}`; this comment updates when the next check or review finishes.",
        FAIL: (f"`{sha[:7]}` does not qualify for an automatic merge (❌ below). A new push runs the "
               "gate again; otherwise a person reviews and merges it."),
    }[verdict]
    icon = {OK: "✅", WAIT: "⏳", FAIL: "❌"}
    lines = [REPORT_MARK, f"**Agent merge gate:** {head}", "", "| Rule | | Detail |", "|---|---|---|"]
    lines += [f"| {name} | {icon[state]} | {detail} |" for name, state, detail in rows]
    lines += ["", "Policy: docs/decisions/ADR-0049_Auto-merge_qualifying_agent_PRs_into_develop.md"]
    return "\n".join(lines)


def git(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run(["git", *args], capture_output=True, text=True)


def is_fixing(look: Lookups, issue: int, sha: str) -> bool:
    return gate.fix_running(look.comments(issue), sha, look.fix_job_live)


def recheck(look: Lookups, pr_number: int, sha: str, repo: str) -> str | None:
    """Read the PR and its issue again just before the merge; why not to merge, or None."""
    pr = look._api(f"repos/{repo}/pulls/{pr_number}")
    if pr.get("state") != "open" or pr["head"]["sha"] != sha:
        return f"the PR changed since the check (head {pr['head']['sha'][:7]}, {pr.get('state')})"
    match = gate.BRANCH.match(pr["head"]["ref"])
    if not match:
        return "the PR is not from an agent branch"
    number = int(match.group(1))
    failed = [f"{name}: {detail}" for name, state, detail in
              pr_rows(pr, look.issue(number), repo, is_fixing(look, number, sha)) if state != OK]
    return "; ".join(failed) or None


def check_one(look: Lookups, pr: dict, number: int, repo: str, out_dir: Path, leave_p2: bool) -> str:
    """Write <pr>.md and <pr>.old (the current report comment), and return the decision and
    the comment id: a number, `-` for none yet, or `?` when the comments could not be read."""
    sha = pr["head"]["sha"]
    try:
        comments = look.comments(pr["number"])
    except Exception as error:  # noqa: BLE001 - report it on the PR and go on with the others
        print(f"merge gate: #{pr['number']}: {error}", file=sys.stderr)
        return "fail ?"
    mine = next((c for c in comments if c["user"]["login"] == REVIEW_BOT
                 and (c.get("body") or "").startswith(REPORT_MARK)), None)
    (out_dir / f"{pr['number']}.old").write_text(mine["body"] if mine else "", encoding="utf-8")
    comment = str(mine["id"]) if mine else "-"
    try:
        git("fetch", "-q", "origin", sha).check_returncode()
        numstat = git("diff", "--numstat", "-z", "-M", f"origin/develop...{sha}")
        numstat.check_returncode()
        up_to_date = git("merge-base", "--is-ancestor", "origin/develop", sha).returncode == 0
        rows = evaluate(pr, look.issue(number), sha, look.check_runs(sha), comments,
                        look.thumbs_up(pr["number"]), numstat.stdout, repo, up_to_date,
                        look.review_comments(pr["number"]), leave_p2, is_fixing(look, number, sha))
    except Exception as error:  # noqa: BLE001 - one PR's error must not stop the others
        rows = [("Read the PR", FAIL, f"could not read it: {str(error).splitlines()[0][:200]}")]
    verdict = decision(rows)
    (out_dir / f"{pr['number']}.md").write_text(report(rows, sha, verdict), encoding="utf-8")
    return f"{verdict} {comment}"


def main() -> None:
    """Check every open agent PR, not only the one whose run started this job.

    GitHub keeps one waiting run per concurrency group and cancels the older one, so a run for
    another PR may never happen. Checking them all means the run that replaced it covers it.
    """
    repo = os.environ["GITHUB_REPOSITORY"]
    look = Lookups(repo)
    if sys.argv[1] == "--recheck":
        reason = recheck(look, int(sys.argv[2]), sys.argv[3], repo)
        if reason:
            print(reason)
        sys.exit(1 if reason else 0)
    leave_p2 = sys.argv[1] == "--leave-p2"
    out_dir = Path(sys.argv[-1])
    for pr in look._pages(f"repos/{repo}/pulls?state=open"):
        match = gate.BRANCH.match(pr["head"]["ref"])
        if not match or (pr["head"].get("repo") or {}).get("full_name") != repo:
            continue
        result = check_one(look, pr, int(match.group(1)), repo, out_dir, leave_p2)
        print(pr["number"], match.group(1), pr["head"]["sha"], result)
        print(f"merge gate: #{pr['number']} {result}", file=sys.stderr)


if __name__ == "__main__":
    main()
