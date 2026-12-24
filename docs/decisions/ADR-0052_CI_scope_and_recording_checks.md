# ADR-0052 Scope CI and share the macOS recording bundle

## Context

The [baseline run](https://github.com/daichi-hotta/mojiroku/actions/runs/50593794955)
spent 1,099 seconds in the mic app test and built two copies of the same app. The
meeting test lost most of its speech on that run. The same tree passed on develop.
The runner queue, Cargo cache state and model generation all vary across runs.

## Decision

Use the [scope table](../../eval/app/README.md) for PRs into develop. Read the merge
diff with renames disabled so both paths count. Keep required check names and require
a successful plan. Cancel superseded develop pushes and merge-bot dispatches. PRs to main and manual
runs run the full suite (merges into develop did too until the update of 2026-12-25 below). The signing workflow filters direct pushes by the paths in
`signed.yml`, including `docs/` and `landing/`. The merge bot dispatches signing
explicitly for every merge. Edits to agent PR descriptions run CI because the
agent consumes the latest run by number. Other title and body edits skip the
jobs under separate check names. It keeps its own release build and credentials.

Build the ad-hoc app once with release LTO disabled and 16 codegen units. Check
entitlements before upload and after extracting the tarball. The two recording jobs
can start as soon as the bundle is ready. Use the CPU for Whisper on hosted Macs
and select the output before recording. In a [trial](https://github.com/daichi-hotta/mojiroku/actions/runs/50597319496)
the saved Japanese transcript had CER 0.020 in both flows. A single pass leaves
the intermittent capture issue open.

Use a hash-checked 0.5B model to exercise the minutes flow in develop PRs. Keep
the product prompt so template changes reach the sidecar. Check the product models
with the Japanese pipeline prompt when the evaluator changes, on human dispatches, weekly on the default branch
and before merging to main. These checks cover language, output and truncation.
Reviewers still evaluate factual accuracy on real meetings.

## Costs and alternatives

The [Linux sidecar trial](https://github.com/daichi-hotta/mojiroku/actions/runs/50600820345/job/156135108548)
took 177 s with an empty compiler cache, 26 s with C++ hits, 16 s with Rust and C++
hits, and under a second with Cargo's target intact. Keep Cargo caching and add
a bounded compiler cache to the Linux pipeline. Limit large cache writes to long-lived
branches. A different runner image invalidates native build paths.

The hosted public runners already support the required virtual audio devices and
permissions. A paid Mac pool would need those checks repeated and separate
infrastructure for PRs. Keep the hosted runners and monitor queue time separately
from execution time.

## Update on 2026-12-25. Shorter recordings, fewer of them after a merge

GitHub runs 5 macOS jobs at once on every plan below Enterprise. Over the 42 hours before this
change they held 116 hours of jobs, and in a quarter of that time a job was waiting. A PR
with recordings took 21 minutes without a queue, 27 at the median and 45 at the 90th percentile.

- Whisper turbo on the CPU of the hosted Mac took 6 minutes for 46 s of speech, and 11 for a
  meeting. Those two waits filled most of both recording jobs. PRs to develop now use Whisper small, as
  they already use a small summary model. The recording, the interface, the queue, the
  database and the speaker separation stay the same. What turbo itself writes on a Mac is checked after the
  merge by the Signed build, and before a release by the PR to main.
- A merge into develop no longer records in `ci.yml`. The Signed build does it with the
  notarized app, on the newest commit whenever the run before it ends. A recording that
  breaks only with turbo, or only through the combination of two merges, is found later than
  before. The Signed build finished 57 to 128 minutes after the push that started it (20 runs, median
  87), and a merge that just missed a run can wait close to 3 hours. The recordings in `ci.yml` took
  about 25 minutes. The merge gate tries again when it cannot start the Signed build, and its job
  fails if that does not help.
