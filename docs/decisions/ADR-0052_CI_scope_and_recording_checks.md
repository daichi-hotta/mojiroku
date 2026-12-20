# ADR-0052 Scope CI and share the macOS recording bundle

## Context

The [baseline run](https://github.com/daichi-hotta/mojiroku/actions/runs/50593794955)
spent 1,099 seconds in the mic app test and built two copies of the same app. The
meeting test lost most of its speech on that run. The same tree passed on develop.
The runner queue, Cargo cache state and model generation all vary across runs.

## Decision

Use the [scope table](../../eval/app/README.md) for PRs into develop. Read the merge
diff with renames disabled so both paths count. Keep required check names and require
a successful plan. Cancel superseded develop pushes and merge-bot dispatches. PRs to main, manual runs and
pushes run the full suite. The signing workflow filters direct pushes by the paths in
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
