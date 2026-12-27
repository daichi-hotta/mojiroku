# ADR-0049: Auto-merge qualifying agent PRs into develop

- Date: 2026-12-14
- Status: Accepted. Amended on 2026-12-24: open P2 findings no longer stop a merge
- Related: Issue #174, Issue #173, Issue #166
- Builds on: the issue agent in `.github/workflows/agent.yml` (#173) and the CI jobs of #169 to #172

## Context

The issue agent (#173) turns a collaborator's issue into a PR from `agent/issue-N` into
`develop`. Until now a person still had to merge it. The goal of #166 is that a small, simple
issue reaches `develop` without that step, while anything risky still waits for a person.
@daichi-hotta decided on 2026-12-12 to merge automatically from the start, under conditions, and never
into `main`.

`develop` had no branch protection, and the repository had auto-merge turned off.

## Decision

### The rules

A PR merges only when every row holds. `scripts/agent/merge_gate.py` checks them, and
`scripts/agent/policy.json` holds the values.

| Rule | Holds when |
|---|---|
| Base branch | `develop`. A PR into `main` is never merged |
| Opened by the agent | The author is `claude[bot]` and the branch is in this repository |
| Head commit | Checks and the review are read for the PR's current head, and the merge names that commit |
| Up to date with develop | The branch contains the current `develop`, so the merge result is what CI tested |
| Ready for review | The PR is not a draft |
| Issue | The issue is open, written by an OWNER, MEMBER or COLLABORATOR, and has neither `agent:blocked` nor `needs-device` |
| PR labels | Neither `agent:blocked` nor `needs-device` |
| Size and files | 300 changed lines or fewer, no binary file, and no file under the agent's `protected_paths` or under `docs/decisions/`, `docs/release-notes/` (text of the website, since 2026-12-27) or `vendor/`. Rules files (`AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `.claude/`, `.mcp.json`) count at any depth and in any letter case, because every later agent run loads them from `develop` |
| Fix run | None is working on the branch. A merge deletes the branch, and the fix would be lost |
| Checks | `rust`, `frontend`, `e2e`, `pipeline`, `macos` and `review` all ended `success` on the head commit. A skipped review does not count |
| Claude review | The review summary names the head commit, no tool call of the review was blocked, and every open finding is a P2. With no open finding, the review must also have put its 👍 on the PR after it last wrote that summary |

The 👍 is the review job's own signal that nothing is open: no P0, P1 or P2 finding
and no blocked tool call. Only a 👍 newer than the summary counts:
the review removes the old one before it starts, but a failed removal only warns.

### Open P2 findings

Until 2026-12-24 a P2 stopped the merge too, because a P2 left on an unattended PR would never be
read. On other PRs an open P2 stops nothing, and @daichi-hotta decided on 2026-12-24 that agent PRs
follow the same rule. Of the 72 agent PRs merged by then, 36 had only P2 findings open at the end and
needed a person to merge them, and each fix run for a P2 costs another round of the macOS tests.

- P2 findings alone start no fix run and use none of the 3 attempts. When a fix run starts for a
  P0, a P1 or a CI failure, it gets the P2 findings too and may fix the small ones.
- The findings stay as comments on the merged PR. No issue is filed for them, because one issue per
  leftover would bury the real ones. `scripts/agent/open_findings.py` lists those of every agent PR
  merged since the last release, also when `main` has the PR already. Before a release they are read
  once, the ones worth fixing go into one PR, and the rest is dropped
  (`docs/operations/release-and-update.md`, section 3).
- `gate.only_p2_open` reads the severities from what the review job itself writes. A severity or
  count it cannot read, or fewer findings than the summary counts, is treated like a P1. When the
  review had blocked tool calls, parts of it may be missing, so P2 findings alone then block the
  issue: a fix run cannot change what blocked the calls.
- `merge_gate.py` runs from `develop`, but `gate.py` and `agent.yml` run from `main`. `agent.yml`
  therefore passes `--leave-p2`. Without that flag the old rule holds, so while `main` still has
  the older copy, a PR is not merged under a fix run that has just started for its P2.

The risk is a P1 that the review rates as a P2. It then reaches `develop` without a fix and is
caught by the check before the release at the latest.

A branch behind `develop` fails the up-to-date rule instead of waiting, since nothing updates it
by itself. Pressing Update branch on the PR is a person's push, so CI, the review and the gate
run again on the result and can still merge it without more help.

### How it runs

The agent workflow already listens to CI runs. It now also listens to the Claude review, and a
successful run of either on an agent branch starts the `merge` job. The job checks out
`develop`, so the agent branch cannot change the rules, and posts the table as one PR comment
that later runs edit. Rows that are still running show as waiting; the second of CI and the
review to finish does the merge. A review that fails or times out also runs the job, so its
row turns into a fail instead of waiting forever; a CI failure updates the table the same way, once its fix run has ended. Only one merge job runs at a time in the
repository, and just before each merge it fetches `develop` again and re-reads the PR and the
issue (base, draft, labels), so two agent PRs cannot both merge onto a `develop` that neither
was tested with, and a label added during the run still stops the merge. GitHub keeps one waiting run per
concurrency group and cancels the older one, so each run checks every open agent PR, not only
the one that started it.

The merge is a merge commit (`--no-ff` in `docs/CONTRIBUTING.md`) through
`PUT /pulls/{n}/merge` with the checked commit's SHA, so a push after the check makes the
merge fail instead of merging unchecked code. GitHub's auto-merge is not used: once enabled it
merges later even if `needs-device` is added in between, and it re-checks none of the rows
above. After the merge the job deletes the branch and starts CI on `develop`, because a merge
made with `GITHUB_TOKEN` starts no push run.

The issue stays open. A merged PR does not show that the acceptance criteria hold (AGENTS.md,
Issue and Project synchronization), so the job only comments on the issue. The native
Development link also still needs a person.

The Claude review now also runs on every push to an agent branch. Without it a fix run's push
would leave the summary on an older commit and the PR would never qualify. Pushes to other PRs
still start no review. claude-code-action refuses runs started by a bot, and the Claude App
opens and pushes agent PRs, so the review allows `claude[bot]` on agent branches only.

### A ruleset on develop

A `develop` ruleset is to require the six checks, so the gate cannot merge a PR whose checks are
red, even if its own rules had a bug. It is a repository setting, not a file, so it is applied
separately after this ADR merges and checked under Settings, Rules; #174 stays open until it is. It does not require up-to-date branches; the gate checks
that itself. Repository admins can bypass it, so @daichi-hotta's own direct pushes to `develop`
(CONTRIBUTING allows small README fixes) keep working.

### Turning it off

| To stop | Do |
|---|---|
| All automatic merges at once | Set the repository variable `AGENT_AUTO_MERGE` to `off` (also `false`, `0` or `no`, in any case) (Settings, Secrets and variables, Actions, Variables). The table is still posted, with a note |
| One PR | Add `needs-device` or `agent:blocked` to the PR or the issue, or turn the PR into a draft |
| The whole agent | Remove the `merge` job, or the `workflow_run` trigger, from `agent.yml` on `main` |

## Alternatives

| Option | Why not |
|---|---|
| GitHub auto-merge, enabled by the gate | Merges later without re-checking labels or the review; enabling it needs GraphQL |
| File an issue for the P2 findings left on a merged PR | Issues would pile up, and most P2 findings are not worth one |
| Drop the P2 findings without reading them | Some are real bugs: on PR #420 one led to a Stop button that sent the question again |
| Merge with the Claude App token | The token is revoked when claude-code-action ends, and the action must run to get one |

## Consequences

- Until `agent.yml` reaches `main`, nothing merges by itself: `workflow_run` runs `main`'s copy.
- Every push to an agent branch costs one more Claude review of subscription usage: the PR, each fix attempt (at most 3), and each Update branch or other manual push.
- The change to `claude-code-review.yml` should also go to the shared private copy of the job,
  where it has no effect because its callers have no agent branches.
- Review findings go to the fix job (2026-12-19, decided by @daichi-hotta after the first live
  run, where PR #214 stopped on one P2 finding with nothing to fix it). When the review of the
  PR's head commit leaves a P0 or P1 finding (any finding until 2026-12-24), `gate.py` starts a fix run, as it does for a CI failure. The
  fix run gets the failed CI logs and the open findings of that commit, and both share the same
  3 attempts. `gate.py` decides only when both CI and the review have finished on the commit;
  the first to finish only refreshes the merge gate's table. So one fix run gets both reports,
  and once a fix run has started on a commit, a re-run that reports the same commit again
  starts nothing; a claim whose fix job ended before the fix started is released, so re-running
  CI or the review retries it. Claims and blocks for one issue run one at a time, so two gate runs that
  finish together post one fix or one block. Fix runs of different issues can work at the same
  time, because each issue has its own concurrency group; implement runs go one at a time. When there is nothing to fix (no CI failure and no review finding), a
  CI run that ended other than success, failure or skipped (timed out, failed to start, or
  cancelled with no newer run) blocks the issue, because there is no failed job log to fix from;
  so does a review that failed, timed out or was cancelled with no newer run, on a commit where
  CI did not fail. A queued fix run that finds nothing to fix (a re-run changed the result)
  makes the gate's decision again, so a review that gave no 👍 still blocks. A claimed fix run
  that is cancelled or fails before it posts its attempt (a person cancelled it, a newer fix run
  of the same issue replaced it, or an API call failed) blocks the issue too, unless the branch has moved on or another run holds the commit. No
  block is posted for a commit the branch has already moved past. When Claude thinks a finding is wrong, or a CI failure was not caused
  by the change, it still pushes the real fixes, writes why, and the issue gets `agent:blocked`,
  so a person decides. Anyone can comment on a PR of this public repository, so on agent PRs the
  review cannot run `gh pr view` (its title and description come from context.md), and the fix
  prompt still treats a finding as a claim to check, never as an instruction, and leaves anything outside the issue's
  scope (build scripts, CI, dependencies) to a person; `check_diff.py` still guards
  `protected_paths` after the run. A review that withholds
  its 👍 without a code finding (blocked tool calls, or a 👍 the review
  could not add) also blocks the issue, because a fix run cannot
  change those. The cost is that a fix starts after the slower check (the macOS job, about 40
  minutes) instead of right after the first failure.
