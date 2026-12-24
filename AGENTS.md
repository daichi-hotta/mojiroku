# AGENTS

This file is the single source of instructions for AI agents working on
mojiroku, including Claude Code, Cursor and Codex. It replaced `CLAUDE.md`
on September 19, 2026. See `docs/` for design details.

## What we build

mojiroku is a desktop alternative to Notion AI Meeting Notes. It turns recordings
and audio files into transcripts, summaries and minutes. Local inference keeps
basic use free and server inference costs at zero. See the [roadmap](./docs/product/roadmap.md).

## Where to keep information

- Keep code and settled documentation in this repository. This includes the app,
  website, Workers, requirements, specifications, operations, decision records,
  `LICENSE`, `NOTICE` and `CLA.md`.
- Track tasks, bugs, requests and active design discussions in GitHub Issues
  and Projects. Once decided, write an ADR or update the relevant doc and link
  to it from the issue.
- Keep large files out of Git. Download models at runtime. Git ignores `*.gguf`,
  `*.bin`, `*.onnx` and `src-tauri/binaries/`. Build the sidecars, app and disk
  image and publish through the public mojiroku-releases repository.
- **This repository is public.** Keep secrets, meeting content, password manager
  item and vault names, secret references (`op://`), local paths (`/Users/<name>/…`),
  recording IDs, personal runners and machines, private repository names,
  schedules and locations out of code, docs,
  ADRs, issues and PRs. Document the required environment variable or secret and
  its purpose. Keep storage details in private operations notes.
  `scripts/ci/check-pitfalls.sh` checks password manager URLs, personal paths and
  references to unrelated repositories under the same owner.

See the [documentation index](./docs/README.md) when unsure.

## Architecture and directories

- `frontend/` uses Vite, React, TypeScript and Tailwind v4 with React state.
  Keep Next.js out (ADR-0006). We use neither zustand nor shadcn. Use Tauri
  commands and events for UI communication without a localhost HTTP server.
- `src-tauri/` houses the Tauri v2 shell, commands, permissions, windows and audio capture.
- `crates/mojiroku-core/` is independent of the UI. Symphonia and rubato decode
  to 16 kHz mono f32. whisper-rs uses whisper.cpp with Metal. Silero detects
  speech. sherpa-onnx makes the voiceprints and, for more than eight speakers, uses
  pyannote segmentation 3.0 ONNX without PyTorch (ADR-0004/0009/0070). Optional OpenAI
  and Anthropic summaries use ureq and user keys.
  `SqliteStore` uses rusqlite, WAL and FTS5 trigram search for recordings,
  transcripts, summaries, speakers and jobs (v5, ADR-0024). Schema v6 added
  `recordings.mic_offset_ms` for the timing difference between tracks (#65).
- `crates/mojiroku-llm/` runs llama.cpp with Metal as a separate executable.
  It reads the prompt and writes the summary to stdout.
- `crates/mojiroku-stt/` runs Cohere Transcribe (ADR-0066) and Nemotron diarization
  (ADR-0067/0070) through transcribe.cpp as a separate executable. `helper.rs` in the core
  starts it and sends the audio.
- `crates/mojiroku-mcp/` exposes read-only meeting history over rmcp stdio (ADR-0010).
  **Since 2026-09-03 it is registered as a Tauri `externalBin` and shipped inside the .app as `Contents/MacOS/mojiroku-mcp`** (Issue #63, PR #64), purely so it gets the same hardened-runtime signing and notarization as the LLM sidecar. The app itself never spawns it: the launcher is the MCP client (Claude Desktop / Claude Code), and the webview holds no shell permission at all (`src-tauri/capabilities/default.json`): only Rust code spawns `mojiroku-llm`, through `ShellExt::sidecar`, which the capability ACL does not gate. Do not remove the `binaries/mojiroku-mcp` entry from `tauri.conf.json`; `docs/guides/mcp.md` points users at the bundled path. `--relay` (ADR-0053 part 2, one Mac only for now) dials out to `workers/mcp-gateway` over a WebSocket. `src/relay.rs` and the gateway's `relay-protocol.ts` are two ends of one protocol: change them together, run the gateway tests with `MOJIROKU_MCP_BIN` set, and never store or log a request or response body on either end.
- `eval/diarization/` contains reference labels and scripts, excluding audio and
  models (ADR-0028). `eval/stt/` compares greedy and beam-5 decoding on FLEURS
  using character and word error rates (ADR-0033). Keep audio and raw output
  out of Git. `reference.py` reports only numbers for private meetings.
- `landing/` serves Astro assets on Cloudflare Workers. The release handler in
  `worker/releases.ts` serves `/download`, `/releases/*` and `/updater/latest.json`
  from R2 with a GitHub Releases fallback (ADR-0055).

## Constraints to read first

- Keep llama.cpp out of mojiroku-core. It conflicts with whisper.cpp at runtime
  even if linking succeeds ([ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)). See the review rules below.
- Apply Silero separately and restore timestamps after removing silence ([ADR-0008](./docs/decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)).
- Build the target-specific sidecars before building the workspace or Tauri.
  See the build commands below.
- Models download to `~/Library/Application Support/com.daichi0812.mojiroku/models/`.
  Allow 547 MB for Whisper large-v3-turbo and 864 KB for Silero. For summaries
  use Qwen3.5-9B Q4_K_M (5.7 GB) on machines with at least 16 GB and Qwen3.5-4B
  Q4_K_M (2.7 GB) on smaller machines (ADR-0044). Qwen2.5-7B remains selectable
  and existing installations can keep it.
  Full Whisper large-v3 q5_0 (1.08 GB) is an explicit offline option in Settings (ADR-0034). Turbo remains the default and is always used by live transcription. `jobs.params.transcription_model` captures the choice at enqueue time; pass it through every offline route, including both meeting tracks. Old settings/jobs default to turbo without a schema migration.
  Cohere Transcribe 2.0 (1.40 GB) is a third offline choice on trial. It cannot use the list of terms (ADR-0066).
  Nemotron 3 Diarization (109 MB) tells up to eight speakers apart and is the default (ADR-0070). `jobs.params.diarization_model` captures the choice like the transcription model: empty is Nemotron, the segmentation model's file name is pyannote with clustering for larger meetings, which also steps in when Nemotron cannot be downloaded. TitaNet still makes the voiceprints (ADR-0067).
- VAD prevents repeated phrases such as “ご視聴ありがとうございました” (“Thanks for watching”) during silence.
  Since 2026-09-05 the padded VAD spans are separated by 1 s of silence before whisper sees them (gap-free concatenation made whisper merge utterances and drop short replies), and a VAD result with no speech returns an empty transcript instead of falling back to the raw PCM ([ADR-0031](./docs/decisions/ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md)). Do not lower the Silero thresholds without re-running the silence fixtures in that ADR.
- Very quiet audio receives bounded gain (up to 16x) for **VAD analysis only**; Whisper and diarization still use the original samples. Keep the no-speech result empty. The level estimate ignores digital-silence blocks and resists isolated loud sounds (ADR-0035); `vad_spans_cli` defaults to this preparation and accepts a final `raw` argument for baseline comparisons.
  The live worker skips only all-zero tails when a VAD model is present so quiet speech can reach that preparation; without VAD it retains the RMS 0.001 guard.
  A configured live VAD is mandatory for each inference call (`with_required_vad`): a failed or removed model skips that preview attempt instead of decoding raw audio. Recording continues.
- The transcription language is always `"ja"` or `"en"` (ADR-0051): `effective_transcribe_language` maps an unset, `"auto"` or `"mixed"` value to the app language, and every route snapshots it (`stt_lang` for offline jobs). A meeting starts with it, and `set_meeting_language` or a change in Settings switches the rest of the meeting (ADR-0061). The final transcription follows the saved switches. Settings no longer offers Auto or mixed. Turbo and greedy remain defaults.
  Core still runs jobs queued by older versions with `stt_lang: None` (Auto) or `"mixed"` exactly as queued. `"mixed"` (ADR-0036) is consumed by the core before Whisper parameters are built; never send this marker directly to Whisper. Mixed mode requires successful VAD and offsets both timestamps and progress across windows. Auto and mixed windows choose between Japanese and English probabilities before decoding (ADR-0039).
- Speaker cleanup, which only the way with pyannote and clustering needs, uses duration to seed anchor groups, then requires at least one second
  of speech and clear voice separation to retain additional brief speakers (ADR-0041).
  Weak individual turns inherit their aggregate cluster's anchor rather than resurrecting
  raw labels. Check both within-speaker consistency and the public brief-speaker suite;
  speaker count alone missed the v0.6.1 fragmentation regression.
  A new brief speaker also needs one turn of at least 1 s, and a cluster of only sub-2 s
  turns must score below the anchor's own short-turn 5th percentile (ADR-0042). A
  one-on-one meeting still produced eight remote speakers under ADR-0041 alone.
  Speaker separation can be re-run on any transcribed recording (Issue #102). For meetings
  only the system track is re-diarized with the saved start offset; `self` segments are
  never reassigned (`merge::reassign_meeting_speakers`).
  Lines whose speaker the user corrected stay on that person (ADR-0060). Code that rewrites
  `segments` must decide what happens to `speaker_corrections`.
- Dictation into other apps (`src-tauri/src/dictation/`, ADR-0065) is off by default and
  saves nothing: never write its audio or text to the database, a file or the log. It uses no language
  model. `tidy_text` in the core takes out fillers and settled corrections by rule. A sentence that can
  also mean something else must stay as it was spoken, so widen a rule only with a case for both sides.
- Live translation is an opt-in meeting feature (ADR-0037, updated by ADR-0038), using the separate
  `mojiroku-llm --translate` path with Qwen3.5-9B and `--no-think`. It requires at least 16 GiB
  of detected RAM and its own 5.68 GB cache file; downloading it must not change summary
  selection. Downloads now belong to the app and resume verified partial files (ADR-0038).
  Completed source/translation pairs survive navigation and are saved atomically with the
  recording in SQLite schema v7; final STT does not overwrite them. Keep session/epoch/request
  checks, bounded pending work, and inference cancellation on stop/disable. Live Whisper now reserves the shared heavy-job semaphore atomically;
  release translation's permit only after its child has terminated and been reaped.
- The live transcript of a meeting is saved too (ADR-0048, schema v8 `live_captions`). The live worker keeps every caption in a `LiveCaptionArchive` beside its 80-line display window, under the same IDs as `meeting://live` and `live_translations.source_id`; `stop_and_take` hands it to `stop_meeting_recording`, which saves it in the same transaction as the recording. Final STT and speaker re-runs never touch it, and summaries, search, export and MCP keep using the final transcript only. Rebuild `mojiroku-mcp` with the current core (schema v13 since #355: `recordings.language_switches`; v12 added `action_items.done_at` in #337, v11 `speaker_corrections` in #332, v10 `speaker_rejections` in #227, v9 `speakers.manual` in #260); an older `mojiroku-mcp` refuses a newer DB.
- For Japanese output the summary sidecar blocks every token containing a CJK ideograph outside Windows-31J (simplified Chinese such as 进・报), via a logit bias built from the vocabulary at start-up (ADR-0043). English output and live translation are unchanged. Qwen3.5-4B wrote simplified Chinese in 3/28 gate outputs without it.
- The UI follows the macOS light/dark appearance through one token set in `frontend/src/index.css` (ADR-0045). `designTokens.test.ts` fails on font sizes outside 11/12/13/14/15/18/22 px, ad-hoc `rounded-[Npx]` and hard-coded colours in components. Tailwind v4 inlines `--shadow-*` values at build time, so an appearance-dependent shadow colour must live in a `--mj-shadow-*` variable, not in the shadow token.
- Running jobs stop cooperatively (ADR-0046): a per-job flag bound to the worker thread (`mojiroku_core::cancel`) is checked at every `report_stage` and by the Whisper abort callback. A new heavy stage must go through `report_stage` or call `cancel::check()`, and a job must check the flag again before writing results; otherwise Stop waits for the next boundary or is ignored.
- After a mic or meeting transcription, a background `title` job replaces a default name (「録音」「会議」) using the local summary model only if it is already on disk (ADR-0047). It never sends the transcript to the cloud or starts a download. Title jobs are excluded from recording state (`TITLE_JOB_KIND` in the history row, detail active job and `list_jobs`); keep that exclusion in any new job-state query.
- Two-track meetings drop mic segments that are the remote side leaking into the microphone (ADR-0050): `crosstalk::filter_mic_track` runs between the mic STT and `merge_tracks`, comparing each mic segment's level (its loudest 300 ms) with the system track at `t + mic_offset_ms` and with the owner's level learned from clear own-voice segments. Keep that order and offset convention, keep it best effort, and drop nothing when fewer than three own-voice segments exist. `meeting_cli` and `eval/stt/reference.py` measure it on a private meeting with numbers only.
- Decode prompts in batches of `n_batch` (2048) tokens to avoid
  `GGML_ASSERT(n_tokens_all <= n_batch)` on long meetings.
- Call `whisper_rs::install_logging_hooks()` at the start of `WhisperStt::load()`.
  Per-token timestamp logs can stall long recordings. Speaker detection
  scales linearly at about half the recording duration (ADR-0009).
- Guard every Whisper and sherpa-onnx call and serialize heavy work as described
  below. Live transcription skips a tick when another heavy job is active.

## Signing and distribution

Since v0.4.0, CI signs and notarizes releases (ADR-0022). Set `APPLE_*` through
the environment so Tauri creates a temporary keychain. Keep `signingIdentity`
out of config to allow unsigned local builds. Check credentials before building.
Tauri may warn and finish unsigned if variables are missing.

Keep only audio-input in `src-tauri/entitlements.plist`. Without it, the hardened
runtime denies even the mic permission request. CI runs notarytool and staples
the disk image because Tauri does not notarize it. Keep `MOJIROKU_APPLE_*` in
the `signing` environment restricted to develop and main, out of reach of PRs.

- In PR build and full modes, `ci.yml` checks the ad hoc app using
  `scripts/ci/check-bundle.sh` (ADR-0052).
- On eligible develop pushes and explicit runs after agent merges, `signed.yml`
  verifies the production-style disk image with `scripts/ci/verify-notarized.sh`,
  installs it in Applications and runs `eval/app/run.py`, including audio leakage
  tests (#176). Perform only the manual checks listed by `scripts/ci/release_checks.py`.
  See [release instructions](./docs/operations/release-and-update.md).
- For quarantine warnings on unsigned v0.3.x builds, see the
  [installation guide](./docs/guides/install-macos.md) and ADR-0011.

## Build and run

Use Rust 1.92+, Node 20+, CMake and Xcode on Apple Silicon with Metal.
Install just with `brew install just` if available.

```bash
npm install
npm --prefix frontend install
just dev
just build
```

Without just, run `bash scripts/build-sidecar.sh` before `npm run dev` or
`npm run build`. Both just recipes already do this. A fresh clone lacks
`src-tauri/binaries/<name>-<triple>` for mojiroku-llm, mojiroku-mcp and mojiroku-stt.
A workspace build without them fails with a missing resource path.

```bash
npm --prefix frontend run build
bash scripts/build-sidecar.sh
cargo build --workspace
cargo test --workspace
npx --prefix frontend playwright install chromium  # Once
npm --prefix frontend run e2e                     # Chromium with the fake backend
cargo run --release -p mojiroku-core --example transcribe_cli -- <audio> <models_dir>
```

Check that the staged tree builds in a clean directory using `git checkout-index`.
An overly broad `models/` ignore rule once excluded source files.

## Development workflow

Use `feat/<description>` branches and merge into `develop` with `--no-ff`.
Keep `main` stable and use a PR for each milestone. Never commit directly to main.
Use Conventional Commits such as `feat(core): ...` and `fix(mojiroku-llm): ...`.
Record decisions in `docs/decisions/ADR-NNNN_*.md` with context, alternatives,
reasons and consequences. Keep settled designs, operations and reproduction
instructions in the existing documentation categories.

## Issue and Project synchronization

- PR creation is not complete until each implementation issue has a native
  **Development** link and its Project status has been checked. Follow
  [the issue/PR workflow](docs/CONTRIBUTING.md#issue-and-project-synchronization).
- Use the browser for native links on `develop` PRs; a `Refs`/`Closes` mention alone
  is insufficient. Search by the exact PR URL, preserve existing links, and verify
  with `python3 scripts/sync_issue_project.py --issue N --pr P`.
- After authorized linking, run the same command with `--apply` and explicit
  `--open-status 'In Progress'` for active work, or `--open-status Todo` for deferred
  work. Closed issues must remain **Done**, including historical link backfills.
- Run the checker again after a merge or an authorized issue closure. A merged PR
  does not establish that acceptance criteria are complete. Never close an issue
  or set open work to Done merely to make its Project status match a merged PR.
- Keep public issue progress/checklists current when reporting work. If the browser
  or Project access is unavailable, report the missing link/status as unfinished.

## Code Review Rules

Claude's automated PR review reads this section. Keep the English heading for
compatibility with the former Codex setup, retired on December 7, 2026.
Focus on failures that are easy to miss. Leave formatting and lint to CI.
This file and the ADRs are authoritative.

### Separate the ML runtimes

Do not add llama.cpp dependencies to `crates/mojiroku-core`. Both runtimes
export ggml symbols. The binary can link successfully yet Whisper returns zero
segments. Run llama.cpp in `crates/mojiroku-llm` ([ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)).
The same holds for transcribe.cpp, which stays in `crates/mojiroku-stt` (ADR-0066).

### Calls into C++

Wrap every new Whisper or sherpa-onnx path in `mojiroku_core::ffi_guard::guard`.
Only a C++ catch block can turn these exceptions into an error. A foreign
exception reaching Rust aborts the process despite `catch_unwind`. Allocation
failures under load contributed to three v0.3.0 crashes ([ADR-0021](./docs/decisions/ADR-0021_FFI例外シールドと重処理直列化.md)).

Use the app-wide `HEAVY_ML_JOB` semaphore for transcription, speaker detection
and local summaries. Running them together can exhaust memory on a 16 GB Mac,
cause a crash or leave the system swapping. Choose the correct helper to avoid
missing or duplicate notifications.

- Direct Tauri commands use `commands::acquire_heavy_job`, which reports
  `stage="queued"` while waiting.
- The background worker in `src-tauri/src/jobs.rs` uses
  `commands::acquire_heavy_job_permit` because it sends its own `job://update`.

### Transcript timing

The whisper-rs call `state.full()` bypasses built-in VAD. Extract speech with
`WhisperVadContext`, pass the trimmed PCM to Whisper and map timestamps back
to the original timeline. Otherwise captions drift by the amount of silence
removed ([ADR-0008](./docs/decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)).

### GitHub Actions in a public repository

- Never use `pull_request_target`. Fork code must have no route to base secrets.
- Never register a self-hosted runner here or use its label in `runs-on`.
  Forks control their workflow definitions. Once approved, they could execute
  arbitrary code on the machine and leave files for later jobs. GitHub-hosted
  runners are free for this public repository.
- Pass `github_token: ${{ secrets.GITHUB_TOKEN }}` to
  `anthropics/claude-code-action` in `claude-code-review.yml`. With the Claude
  GitHub App token, a workflow that differs from the default branch can exit
  successfully after a warning without reviewing anything. This happened
  on August 30, 2026. The public repository cannot call the private shared
  workflow. Fix the shared job first and copy the same changes here.
- Use job-level `if:` for checks that may be required on PRs. Workflow-level
  `paths:` or `branches:` filters may leave a required check waiting indefinitely.
  A skipped job counts as successful. Push-only deployments such as
  `deploy-landing.yml` can filter at workflow level.
- In `release.yml`, `signed.yml` and `deploy-landing.yml`, pass updater keys,
  Apple credentials, publishing tokens and Cloudflare tokens only to the steps
  that use them. Job-wide secrets expose signing credentials to third-party
  actions and npm or Cargo build scripts. Pin actions by commit SHA to prevent
  a changed tag or branch from compromising signed updates.

## Verification

- Check performance and compatibility with real audio and data before making
  claims. We once assumed faster-whisper supported Metal. Test quality on real meetings.
- After correcting the same problem twice, add a test or a check to
  `scripts/ci/check-pitfalls.sh` (#168). Automated merges depend on checks.
  Current checks cover llama.cpp and transcribe.cpp dependencies including dev dependencies,
  the Whisper and sherpa-onnx caller allowlist, forbidden PR triggers, exact
  GitHub-hosted runner labels (one review expression exception), action SHAs
  and Docker image digests.
- When adding screens or interactions, update `frontend/e2e/feature-map.json`.
  Playwright runs one test per feature using `frontend/e2e/fake-backend.ts`
  without Tauri (#172). Add responses for new invoke commands or npm tests
  will fail. Native menu bar, notification and microphone behavior is outside
  browser coverage.

### Issue agent (#173)

In `.github/workflows/agent.yml`, Claude handles issues by owners, members or
collaborators labeled `agent:auto`. Writers and the triage job can apply the
label. Device-dependent work gets `needs-device` and stays out of automation.
The agent opens a PR from `agent/issue-<number>` into develop. It waits for
both CI and review before retrying, up to three repairs total. Remaining
problems get `agent:blocked` for human review.

Tests cover author checks in `scripts/agent/gate.py` and `context.py`.
Each run enforces `protected_paths` and size limits from `scripts/agent/policy.json`
via `scripts/agent/check_diff.py`. Issue events run the workflow from main,
so changes take effect after merging there.

After CI and review, `scripts/agent/merge_gate.py` posts the ADR-0049 checks
on the PR. Merge only into develop, never main, with at most 300 changed lines,
no protected paths or `needs-device`, passing checks and a thumbs-up review.
Leave the issue open. Setting `AGENT_AUTO_MERGE` to `off` disables automatic merges.

## Progress and next steps

The project shipped transcription, local and BYOK summaries, VAD, mic recording,
search, speaker detection, MCP, distribution, the UI redesign and in-app updates.
The signed v0.4.0 disk image launched without warnings on macOS 26 with quarantine
intact. Gatekeeper reported “Notarized Developer ID”.

A version bump in `src-tauri/tauri.conf.json` merged into main by PR triggers
`release.yml`. Ubuntu checks eligibility. macos-26 builds and notarizes the app
and disk image, verifies Apple and minisign signatures independently and publishes
to mojiroku-releases. The Worker serves `mojiroku.com/updater/latest.json`.
The 0.2.0 to 0.3.0 update passed on June 30, 2026. Fully automated publishing
succeeded with v0.4.0 on July 3 after granting the publishing token write access ([ADR-0020](./docs/decisions/ADR-0020_自動リリースパイプライン.md)).

English and Japanese support followed on July 4. Coordinate the English site
at `/en/` with English-capable app releases. Japanese defines the dictionary
shape in `frontend/src/i18n`. Keep `settings.language`, `transcribe_language`
and localized error keys in sync with the app. Gather beta feedback on real
meeting summaries and speaker accuracy. Follow the roadmap for current priorities.

## License

This project uses AGPL-3.0-or-later. Contributors must agree to the
[CLA](./CLA.md). See [ADR-0027](./docs/decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md). Identify any third-party code and its license
in a form suitable for [NOTICE](./NOTICE). Never use code of unknown license.

## Further reading

- [Branch, commit, tag and PR conventions](./docs/CONTRIBUTING.md)
- [Documentation locations](./docs/README.md)
- [Decision records and conventions](./docs/decisions/README.md)
