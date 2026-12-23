# Contributing to mojiroku

If this is your first contribution, start with [Issues and pull requests](#issues-and-pull-requests)
and [License and CLA](#license-and-cla).

## Branches

Keep `main` stable and ready to ship. We integrate changes on `develop` and bring
them to `main` together at milestones. Repository rules require a pull request for `main`.

Create a branch for changes to `frontend/src/`, `src-tauri/src/` or `crates/`.
Small README or configuration edits can go directly to `develop`.

| Change | Example branch | Merge into |
|---|---|---|
| Feature or large refactor | `feat/whisper-pipeline`, `feat/summary-templates` | `develop` |
| Bug on develop | `fix/segment-merge-offset` | `develop` |
| Urgent fix for a shipped version | `hotfix/model-load-crash` | Both `main` and `develop` |

Use short, specific English names in kebab-case. Delete the branch after merging.
Keep `main` and `develop` permanently.

## Before merging

For a feature branch, check for regressions, update the relevant settings and docs
(including specifications and decision records), and review the changes yourself
or ask someone else to review them.

Merge `develop` into `main` when a milestone, release or demo is ready.
Run the Rust and frontend tests and check the whole app manually. Remove temporary
debugging code and hardcoded values. Check the README, docs and configuration
against the current behavior.

## Commits and tags

Use Conventional Commits in the form `<type>(<scope>): <subject>`.
Choose `feat`, `fix`, `docs`, `refactor`, `test`, `chore`, `perf` or `build`.
The scope identifies the area, such as `frontend`, `tauri`, `core`, `docs` or `ci`.

- `feat(core): add whisper-rs STT wrapper`
- `docs(adr): record sherpa-onnx diarization`

Use `release/vX.Y` for versions such as `release/v0.1` and `release/v1.0`.
Use `milestone/<name>` for milestones such as `milestone/phase1-mvp` or `milestone/diarization`.

When a change to `version` in `src-tauri/tauri.conf.json` reaches `main`, CI builds,
signs and publishes the release ([ADR-0020](./decisions/ADR-0020_自動リリースパイプライン.md)).

## Development tools

Follow the [setup instructions](../README.md#build-from-source). Run `just dev` to launch Tauri and Vite.

- The frontend uses strict TypeScript, ESLint, Prettier and Vitest with npm and Vite.
- For Rust in `src-tauri/` and `crates/`, use rustfmt, Clippy and `cargo test`.

**Run `bash scripts/build-sidecar.sh` before `cargo build --workspace`.**
Git ignores the generated binaries in `src-tauri/binaries/`. Without them a fresh
clone can fail with `resource path binaries/mojiroku-llm-aarch64-apple-darwin doesn't exist`.
Both `just dev` and `just build` run the script automatically.

## Issues and pull requests

One person maintains mojiroku. I read every issue, but replies can take several weeks.

### Report a bug

Include the app version (menu bar → About mojiroku), macOS version and Mac model
(Apple Silicon required). Describe how to reproduce the bug, what you expected and
what happened. For audio issues, include the duration, file format and number of speakers.

**Keep recordings and transcripts private.** If I need more details, we can work
out a minimal example together.

### Submit a pull request

- Discuss large changes in an issue first so we can agree on an approach.
- Target `develop` and use Conventional Commits.
- Run `cargo test --workspace` and `npm --prefix frontend run build`.
- Update `docs/` for any behavior changes. Document technical decisions in
  an architecture decision record (ADR) in `docs/decisions/`.

## Issue and Project synchronization

When an agent opens a PR, linking and status verification are part of that task.
This is an agent-run workflow using the existing `gh` login and browser session;
it is not an unattended GitHub Actions job. It does not need a new token or change
shared Project automations.

1. Identify the issues actually implemented by the PR. Use `Refs #N` for partial
   work; use `Closes #N` only when all acceptance criteria are satisfied. Do not
   treat every issue mentioned in a PR as an implementation target.
2. Read the issue's state and Project Status **before** linking. Keep explicit
   deferred work at Todo. Review issue scope before deciding completion.
3. After opening the PR, use the issue's **Development** selector in the browser.
   Search for the **full PR URL**, select only the intended PR, and dismiss the
   selector. Preserve existing links. Confirm the link appears in Development.
   A bare number can match unrelated PR bodies and hide the intended result.
4. Run the checker below. It verifies both the native link and the Project's
   **Linked pull requests** field. Fix any missing link in the browser and rerun.
5. Apply the intended status, then verify again after a merge or issue closure.
   Update the issue's progress/checklists from the actual result. Keep release,
   real-device verification, and other unmet criteria open.

```bash
# Read-only check, scoped to one issue and one or more same-repository PRs.
python3 scripts/sync_issue_project.py --issue 87 --pr 88

# After authorized linking: active open work -> In Progress; closed work -> Done.
python3 scripts/sync_issue_project.py --issue 87 --pr 88 \
  --open-status 'In Progress' --apply

# Historical link on deferred work: restore its previous Todo intent.
python3 scripts/sync_issue_project.py --issue 42 --pr 54 \
  --open-status Todo --apply
```

The default repository comes from `gh repo view`; use `--repo OWNER/REPO` outside
the checkout. Repeat `--pr` when several PRs implement the same issue. Omit `--pr`
only for a status-only check; its success output does not claim link verification. With multiple
Project memberships, select the intended existing Project using `--project-id`.
Archived items, inaccessible Projects, ambiguous fields, and truncated API lists
are reported as blockers rather than silently skipped.

| Issue state / intent | Result |
|---|---|
| Closed, including a historical link | Done |
| Open and explicitly active | In Progress |
| Open and explicitly deferred | Todo |
| Open, no explicit status requested | Preserve the current status; missing status becomes Todo |
| Open but already marked Done | Require an explicit Todo/In Progress choice |

The script is read-only unless `--apply` is passed, checks for concurrent changes,
and reads back the result. It never creates links or closes issues. Exit codes:
`0` = verified, `1` = missing link or unapplied status correction, `2` = API,
ambiguity, concurrency, or verification error. Do not report completion after a
nonzero exit. Creating a PR does not authorize unrelated issue closures.

**Why the browser step is needed:** GitHub interprets closing keywords only for
PRs targeting the default branch (`main` here), so they do not create native links
on feature PRs targeting `develop`. A closing keyword in a commit can close the
issue later without populating the PR link. See [GitHub's linking rules](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/linking-a-pull-request-to-an-issue).
Project link automations can also change Status when a merged PR is linked to an
already-closed issue, so run the status correction **after** linking. See
[built-in Project automations](https://docs.github.com/en/issues/planning-and-tracking-with-projects/automating-your-project/using-the-built-in-automations).

Validate changes to the helper with:

```bash
python3 -B -m unittest discover -s scripts -p 'test_sync_issue_project.py'
```

## License and CLA

mojiroku uses [AGPL-3.0-or-later](../LICENSE). **To contribute code, agree to the
[CLA](../CLA.md)** by commenting “I agree to CLA.md” on your PR. We plan to use
`cla-assistant` for first-time contributors, but it is not configured yet.

You keep your copyright. The CLA lets the project relicense your work so it can
use distribution channels such as the Mac App Store whose terms may conflict with
the AGPL. See [ADR-0027 §§4–5](./decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md).

For third-party code, identify the license and provide attribution suitable for
[NOTICE](../NOTICE). We cannot accept code with an unknown license.
