# AGENTS

Single source of instructions for AI agents working on mojiroku (Claude Code, Cursor, Codex). Replaces `CLAUDE.md` (September 19, 2026). See `docs/` for full design documentation.

## What we build

mojiroku is a free, local macOS desktop alternative to Notion AI Meeting Notes. It turns recordings and audio files into speaker-labeled transcripts, summaries, and minutes using local inference so server inference costs stay at zero. See the [roadmap](./docs/product/roadmap.md).

## Where to keep information

- **Repository:** Code, settings, settled documentation (requirements, spec, operations, ADRs), `LICENSE`, `NOTICE`, and `CLA.md`. See [docs/README.md](./docs/README.md).
- **GitHub Issues and Projects:** Tasks, bugs, feature requests, and open design discussions. Once settled, write an ADR or update the relevant doc and link back from the issue.
- **Outside Git:** Model weights (`*.gguf`, `*.bin`, `*.onnx`) download at runtime to `~/Library/Application Support/com.daichihotta.mojiroku/models/`. Generated sidecars in `src-tauri/binaries/` are ignored; releases ship in `daichi-hotta/mojiroku-releases`.
- **Public repository hygiene:** Keep secrets, meeting content, password manager vault/item names, `op://` references, personal local paths (`/Users/<name>/...`), recording IDs, private runner or machine names, private repository names, schedules, and locations out of code, docs, ADRs, issues, and PRs. Name the required environment variable or secret and its purpose instead, and keep storage details in private operations notes. `scripts/ci/check-pitfalls.sh` checks password manager URLs, personal paths, and references to unrelated repositories under the same owner.

## Architecture and directories

| Path | Responsibility |
|---|---|
| `frontend/` | Vite, React, TypeScript, Tailwind CSS v4 with plain React state (no Next.js per ADR-0006, no zustand/shadcn). Communicates via Tauri commands and events with no local HTTP server. |
| `src-tauri/` | Tauri v2 desktop shell: windows, permissions, audio capture, sidecar spawning, packaging. |
| `crates/mojiroku-core/` | UI-independent pipeline: Symphonia/rubato (16 kHz mono f32), `whisper-rs` (Metal), Silero VAD, `sherpa-onnx` (voiceprints, and pyannote seg-3.0 ONNX without PyTorch for more than eight speakers; ADR-0004/0009/0070), optional OpenAI/Anthropic via `ureq`, and `SqliteStore` (`rusqlite`, WAL, FTS5 trigram, schema v21). |
| `crates/mojiroku-llm/` | Separate `llama.cpp` (Metal) sidecar binary reading prompts and writing summaries/translations to stdout ([ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)). |
| `crates/mojiroku-stt/` | Separate `transcribe.cpp` executable running optional Cohere Transcribe (ADR-0066) and Nemotron diarization (ADR-0067/0070); `crates/mojiroku-core/src/stt/helper.rs` starts it and sends audio. |
| `crates/mojiroku-mcp/` | Read-only MCP server over `rmcp` stdio ([ADR-0010](./docs/decisions/ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md)), bundled as a Tauri `externalBin` at `Contents/MacOS/mojiroku-mcp` for signing/notarization (#63, #64). Never spawned by the app; MCP clients launch it directly, and the webview holds no shell permission (`src-tauri/capabilities/default.json`; only Rust spawns `mojiroku-llm` via `ShellExt::sidecar`). Keep `binaries/mojiroku-mcp` in `tauri.conf.json` because `docs/guides/mcp.md` points users at the bundled path. `--relay` (ADR-0053, one Mac only for now) pairs `crates/mojiroku-mcp/src/relay.rs` with `workers/mcp-gateway/src/relay-protocol.ts`: update both together, test with `MOJIROKU_MCP_BIN`, and never store or log request or response bodies on either end. |
| `eval/` | Diarization (`eval/diarization/`, ADR-0028), STT (`eval/stt/`, ADR-0033), summary, translation, pipeline, and app E2E harnesses. Keep audio and raw outputs out of Git; `reference.py` reports numbers only for private meetings. |
| `landing/` | Astro website on Cloudflare Workers. `worker/releases.ts` serves `/download`, `/releases/*`, and `/updater/latest.json` from R2 with a GitHub Releases fallback (ADR-0055), and `/arrival` counts visits through `?ref=` links (ADR-0075). `worker/films.ts` answers byte ranges for the home page films, because static assets ignore `Range` and Safari plays no video without it (ADR-0074). |

## Constraints to read first

### Runtime and build boundaries

- **Never link `llama.cpp` into `mojiroku-core`.** Both `llama.cpp` and `whisper.cpp` export ggml symbols; linking succeeds but Whisper silently returns zero segments ([ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)).
- **Build sidecars first.** A fresh clone lacks `src-tauri/binaries/<name>-<triple>` for `mojiroku-llm`, `mojiroku-mcp`, and `mojiroku-stt`. Run `bash scripts/build-sidecar.sh` (or use `just dev` / `just build`) before workspace builds.
- **Guard C++ FFI and serialize heavy ML work.** Wrap every `whisper-rs` and `sherpa-onnx` call in `mojiroku_core::ffi_guard::guard` (ADR-0021) and acquire `HEAVY_ML_JOB`. Live captions wait in line for the permit (`wait_for_live_job`) and keep at most 28 seconds of audio meanwhile.
- **Keep `whisper_rs::install_logging_hooks()` at the start of `WhisperStt::load()`.** Per-token timestamp logs stall long recordings. Speaker detection scales linearly at roughly half the recording duration (ADR-0009).
- **Batch prompt decoding.** Decode LLM prompts in chunks of `n_batch` (2048) tokens to avoid `GGML_ASSERT(n_tokens_all <= n_batch)` on long meetings.
- **Bundle ID `com.daichihotta.mojiroku`** (ADR-0079; `com.daichi0812.mojiroku` up to v0.13.0): `src-tauri/src/data_folder.rs` moves the old data folder at the first start and leaves a link. Get the folder from `commands::resolve_app_data_dir` or `mojiroku_core::app_data::data_dir`, never from Tauri's `app_data_dir()`, which is wrong after a failed move. Give a trial build its own ID, or it moves the data of the installed app.

### Audio, VAD, and transcription

- **Run Silero VAD separately and restore timestamps** ([ADR-0008](./docs/decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)). `state.full()` bypasses built-in VAD, which causes silence hallucinations ("ご視聴ありがとうございました").
- **Keep 1 s silence gaps between VAD spans and return empty on no speech** ([ADR-0031](./docs/decisions/ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md)). Gap-free concatenation merges utterances and drops short replies. Do not lower Silero thresholds without re-running ADR-0031's silence fixtures.
- **Bounded gain applies to VAD analysis only** (ADR-0035, up to 16x). Whisper and diarization still receive raw samples, and no-speech stays empty. The level estimate ignores digital-silence blocks and resists isolated loud sounds; `vad_spans_cli` defaults to this preparation and accepts a final `raw` argument for baseline comparisons. The live worker skips only all-zero tails when a VAD model is present so quiet speech reaches this preparation; without VAD it keeps the RMS 0.001 guard. A configured live VAD is mandatory for each inference call (`with_required_vad`); a failed or removed model skips that preview attempt instead of decoding raw audio, and recording continues.
- **Transcription language is `"ja"` or `"en"`** (ADR-0051, ADR-0061). `effective_transcribe_language` maps unset, `"auto"`, or `"mixed"` to the app language, and every route snapshots it (`stt_lang` for offline jobs). Settings no longer offers Auto or mixed. Mid-meeting switches (`set_meeting_language` or Settings changes) are stored in `recordings.language_switches` and respected by final transcription. Turbo and greedy remain defaults. Core still runs legacy queued jobs with `stt_lang: None` (Auto) or `"mixed"` exactly as queued (ADR-0036); never pass `"mixed"` directly to Whisper. Mixed mode requires successful VAD and offsets both timestamps and progress across windows. Auto and mixed windows choose between Japanese and English probabilities before decoding (ADR-0039).
- **Offline STT models:** `large-v3-turbo` (547 MB) is the default and always used for live captions; full `large-v3` q5_0 (1.08 GB) is an explicit offline option (ADR-0034). `jobs.params.transcription_model` captures the choice at enqueue time; pass it through every offline route, including both meeting tracks. Old settings/jobs default to turbo without a schema migration. Cohere Transcribe 2.0 (1.40 GB) is a third offline choice on trial and cannot use the user terms list (ADR-0066). Nemotron 3 Diarization (109 MB) tells up to eight speakers apart and is the default (ADR-0070); `jobs.params.diarization_model` captures the choice (empty = Nemotron; segmentation model filename = pyannote with clustering for larger meetings, which also falls back when Nemotron cannot be downloaded). TitaNet still makes the voiceprints (ADR-0067). Silero VAD is 864 KB.
- **Lost sound in a meeting** (ADR-0078): ScreenCaptureKit can deliver exact zeros for the rest of a meeting after the playing app or `coreaudiod` stood still for 0.1 s. `audio/capture_loss.rs` notices it, and `system_audio/screen_capture.rs` turns `capturesAudio` of the running stream off and on. In the app nothing else brought the sound back, not even a new stream, although it did in a small test program: test any other remedy in the app. Every block goes through `CaptureWatch::accept`, which fills the gap of the repair; never append to the system track past it, or the two tracks drift apart.
- **Crosstalk filtering in two-track meetings** (ADR-0050): `crosstalk::filter_mic_track` runs between mic STT and `merge_tracks`, comparing each mic segment's peak 300 ms level against the system track at `t + mic_offset_ms` and against the owner's level learned from clear own-voice segments. In a segment that stays, single sentences of the others go away too, but only when the others reach the microphone at all. Keep that order and offset convention, keep it best effort, and drop nothing when neither 3 segments, nor 3 live captions (ADR-0077), nor 10 single seconds hold only the owner's voice. `meeting_cli` and `eval/stt/reference.py` measure it on a private meeting with numbers only.
- **Words that only the live captions have** (ADR-0077): `combine::add_missing_words` adds them to the final Whisper transcript, track by track, before the crosstalk filter drops anything, `merge_tracks` and diarization. Nothing is removed or replaced. Captions of the mic that are leaks are left out first (`filter_mic_track`). Captions carry recording time; `captions_by_track` turns it back into the time of each track. Measure changes with `meeting_cli --live` on real conversations, not on FLEURS alone.

### Speaker diarization and corrections

- **Brief-speaker cleanup** (pyannote + clustering path only; ADR-0041, ADR-0042): Seed anchor groups by duration, require at least 1 s of total speech, at least one turn of 1 s or longer, and clear voice separation to keep a new brief speaker. Any cluster of only sub-2 s turns must also score below the anchor's own short-turn 5th percentile (a one-on-one meeting produced eight remote speakers under ADR-0041 alone). Weak turns inherit their aggregate cluster's anchor rather than resurrecting raw labels. Verify both within-speaker consistency and the public brief-speaker eval suite (speaker count alone missed the v0.6.1 fragmentation regression).
- **Re-diarization and manual corrections** (#102, ADR-0060): Re-diarizing a meeting uses the saved `mic_offset_ms` (`merge::reassign_meeting_speakers`) and never moves a line to the other track. A line is the microphone's when its speaker is `self` or has a label of `room::is_room_label` (people in the same room, ADR-0085), so keep those labels. Hand-corrected lines persist across re-diarization, so any code rewriting `segments` must explicitly handle `speaker_corrections`.

### Summaries, translation, and dictation

- **Summary model tiers** (ADR-0030, ADR-0044): Qwen3.5-9B Q4_K_M (5.7 GB) on Macs with 16 GB+ RAM; Qwen3.5-4B Q4_K_M (2.7 GB) below 16 GB. Qwen2.5-7B remains selectable and existing installations can keep it (never chosen automatically).
- **Simplified-Chinese logit bias** (ADR-0043): For Japanese summaries and translations into Japanese (ADR-0071), `mojiroku-llm` blocks tokens containing CJK ideographs outside Windows-31J (e.g. `进`, `报`). English output is unaffected.
- **Auto-titling** (ADR-0047): After a mic or meeting transcription, a background `title` job replaces a default name ("録音", "会議") using the local summary model only if it is already cached on disk; it never downloads models or calls cloud APIs. Keep `TITLE_JOB_KIND` excluded from recording state (history row, detail active job, `list_jobs`, and any new job-state query).
- **Live translation** (ADR-0037, ADR-0038, ADR-0080): Opt-in, requiring 16 GiB+ RAM and its own 5.68 GB file (Qwen3.5-9B) without affecting summary selection. Downloads resume verified partial files. `mojiroku-llm --translate-live` stays loaded while captions come and translates up to six side by side; `HEAVY_ML_JOB` is held for one turn, so the live captions run in between. Any other holder of that permit that loads a model must call `live_translation::unload` first (`acquire_heavy_job_for` and `run_one_job` do), and nothing may end the sidecar without waiting until it is reaped. Completed pairs persist atomically in schema v7 (`live_translations`) and are untouched by final STT. Keep the session/epoch checks and compare the source text of every answer: a caption can change during its turn.
- **Dictation** (`src-tauri/src/dictation/`, ADR-0065, ADR-0072): Off by default and uses no LLM. Text and audio go only into the history (`dictations.db` and `dictations/`), never into `mojiroku.db` or the log, and nothing else may read it; the audio is deleted after 3 days. The parts that touch the system have a second file for Windows in `dictation/windows/` with the same functions (ADR-0093); everything else in `dictation/` is for both, except `guide.rs` and `layout.rs`, which only macOS needs. `tidy_text` removes fillers and clear self-corrections by rule; ambiguous text stays verbatim, so widen rules only with positive and negative test cases.

### Database, jobs, and UI

- **SQLite schema history:** Currently v21 (`v5` job queue ADR-0024, `v6` `recordings.mic_offset_ms` #65, `v7` `live_translations` ADR-0038, `v8` `live_captions` ADR-0048, `v9` `speakers.manual` #260, `v10` `speaker_rejections` #227, `v11` `speaker_corrections` #332, `v12` `action_items.done_at` #337, `v13` `recordings.language_switches` #355, `v14` `segment_translations` ADR-0062, `v15` `recording_participants` #489, `v16` track and times of `live_captions` ADR-0073, `v17` data only: names and empty owners in old minutes ADR-0082, `v18` `recording_notes` #644, `v19` `minutes_files` ADR-0092, `v20` `recording_tags` and `minutes_files_owed` ADR-0092, `v21` `summaries.before_removal` and `tidy_up_owed` ADR-0095). Rebuild `mojiroku-mcp` whenever the schema advances; an older binary refuses a newer DB.
- **Removed passages** (ADR-0095): `audio/silence.rs` counts how often a file was silenced. Code that reads audio of a recording and writes a copy of it has to compare `changes` before and after, as `audio/flac.rs`, `backup.rs` and `with_sources` in `commands/recording.rs` do, or the words come back. A new table with something that was said needs a line in `store/passage.rs`.
- **Backup** (ADR-0094): `store/backup.rs` copies every table with a `recording_id`. Name a new table in `LEFT_OUT` if it belongs to one computer, and give each new one a row in `fill` of its test. A new table without `recording_id` that belongs to a recording needs code of its own there, as `action_items` has.
- **Live captions** (ADR-0017, ADR-0073): `mojiroku_core::live` transcribes the mic and the system track one after the other in one `HEAVY_ML_JOB` turn; `live_stt.rs` is only the thread around it. Never mix the tracks again. A track without speech costs no Whisper run, and `LiveCrosstalk` applies ADR-0050 while recording, with these exceptions: it judges whole parts and no single sentences, does not look for 1.2 seconds of the owner in a part, it does not learn the owner's level from single seconds, with fewer than 3 own-voice lines it drops what rises and falls with the system track and is 10 dB quieter, and it silences a leak before Whisper. A mic-only recording (#473) uses the same worker with one track and the same screen (`MeetingView`, `meeting.micOnly`). Caption IDs are even for the system track and odd for the mic, so sort by `start_ms`, never by ID. Measure changes with `eval/stt/live.py` and the ignored test `replay_a_conversation` on a Mac.
- **Saved live captions** (ADR-0048): `LiveCaptionArchive` saves every caption beside the 80-line display window under the same IDs as `meeting://live` and `live_translations.source_id`, in the same transaction as the recording. Final STT and re-diarization never touch `live_captions`; summaries, search, export, and MCP read only the final transcript.
- **Cooperative cancellation** (ADR-0046): Running jobs check a per-job flag (`mojiroku_core::cancel`) at every `report_stage` and in Whisper's abort callback. Every new heavy stage must go through `report_stage` or call `cancel::check()`, and every job must re-check the flag before writing results; otherwise Stop waits for the next boundary or is ignored.
- **Windows build** (ADR-0084): keep macOS-only code behind `cfg(target_os = "macos")` in its own file (`system_audio/screen_capture.rs`, `mic/macos.rs`), keep the parent of the data folder in `app_data::base_dir()` alone (code gets the folder itself from the two functions of the Bundle ID rule), and hide what Windows lacks with `isWindows` from `frontend/src/lib/platform.ts`. Put the label `windows` on a PR that touches such code: it starts `.github/workflows/windows.yml`, which also builds an unsigned installer and the package for the Microsoft Store (ADR-0087). In that package the folder of the programs changes with every version, so give other programs the alias from `mojiroku_core::msix`, never a path beside `current_exe`. Windows deletes the app data of a Store app with the app, so what has to stay goes to the data folder. The app data holds the models and the web view with its `localStorage`.
- **UI theme tokens and i18n** (ADR-0045): Follow macOS light/dark appearance via `frontend/src/index.css`. `designTokens.test.ts` enforces allowed font sizes (`11/12/13/14/15/18/22 px`), disallows ad-hoc `rounded-[Npx]` and hard-coded colors, and requires appearance-dependent shadow colors in `--mj-shadow-*` variables because Tailwind v4 inlines `--shadow-*` at build time. For localization, Japanese defines the dictionary shape in `frontend/src/i18n` (TypeScript checks English); coordinate the English site at `/en/` with English-capable app releases, and keep `settings.language`, `transcribe_language`, and localized error keys in sync.

## Signing and distribution

Since v0.4.0, CI signs and notarizes releases ([ADR-0022](./docs/decisions/ADR-0022_AppleDeveloperID署名とnotarization.md)). Pass `APPLE_*` via environment variables so Tauri creates a temporary keychain; keep `signingIdentity` out of config so local unsigned builds work. Check credentials before building; Tauri may warn and finish unsigned if variables are missing.

- Keep only `audio-input` in `src-tauri/entitlements.plist`; without it, the hardened runtime denies microphone permission prompts.
- CI runs `notarytool` and staples the `.dmg` separately because Tauri does not notarize disk images. Restrict `MOJIROKU_APPLE_*` secrets to the `signing` environment (`develop` and `main` only).
- In PR build and full modes, `ci.yml` checks the ad-hoc app with `scripts/ci/check-bundle.sh` (ADR-0052). On eligible `develop` pushes and explicit `workflow_dispatch` runs after agent merges, `signed.yml` verifies the production-style disk image with `scripts/ci/verify-notarized.sh`, installs it in Applications, and runs `eval/app/run.py`, including audio leakage tests (#176). Run only the manual checks listed by `scripts/ci/release_checks.py`. See [release-and-update.md](./docs/operations/release-and-update.md).
- For quarantine warnings on unsigned v0.3.x builds, see [install-macos.md](./docs/guides/install-macos.md) and ADR-0011.

## Build and run

Requirements: macOS on Apple Silicon (Metal), Xcode, Rust 1.92+, Node 20+, CMake. Install `just` (`brew install just`) if available.

```bash
npm install
npm --prefix frontend install
just dev        # Builds sidecars and launches Tauri + Vite
just build      # Builds sidecars and bundles app (unsigned locally)
```

Without `just`, run `bash scripts/build-sidecar.sh` before `npm run dev`, `npm run build`, or `cargo build --workspace`.

```bash
npm --prefix frontend run build
bash scripts/build-sidecar.sh
cargo build --workspace
cargo test --workspace
npx --prefix frontend playwright install chromium  # Once
npm --prefix frontend run e2e                     # Chromium with fake backend
cargo run --release -p mojiroku-core --example transcribe_cli -- <audio> <models_dir>
```

Check that the staged tree builds cleanly in a clean directory using `git checkout-index` (an overly broad `models/` ignore rule once excluded source files).

## Development workflow

- Branch from `develop` using `feat/<description>` or `fix/<description>` and merge into `develop` with `--no-ff`. Never commit directly to `main`; promote releases from `develop` to `main` via PR.
- Use Conventional Commits (`feat(core): ...`, `fix(mojiroku-llm): ...`).
- Record settled technical decisions in `docs/decisions/ADR-NNNN_<title>.md` with context, alternatives, reasons, and consequences, and add them to `docs/decisions/README.md`.
- See [roadmap.md](./docs/product/roadmap.md) for current release status and [release-and-update.md](./docs/operations/release-and-update.md) for the version-bump release flow.

## Issue and Project synchronization

- Opening a PR is incomplete until each implemented issue has a native **Development** link and verified Project status. Follow [docs/CONTRIBUTING.md#issue-and-project-synchronization](docs/CONTRIBUTING.md#issue-and-project-synchronization).
- For `develop` PRs, create the native link in the browser's **Development** selector by searching the exact PR URL (a `Refs`/`Closes` mention alone does not link non-default-branch PRs), preserve existing links, and verify with `python3 scripts/sync_issue_project.py --issue N --pr P`.
- After authorized linking, run the same command with `--apply` and explicit `--open-status 'In Progress'` (active work) or `--open-status Todo` (deferred work). Closed issues must stay **Done**. Re-verify after a merge or authorized issue closure. A merged PR does not establish that acceptance criteria are complete; never close an issue or set open work to Done merely to make its Project status match a merged PR.
- Keep public issue checklists current. Report missing browser or Project access as unfinished sync.

## Code Review Rules

Claude's automated PR review reads this section. Keep this exact English heading for compatibility. Focus on subtle failures; leave formatting and lint to CI. This file and the ADRs are authoritative.

### Separate the ML runtimes

Never add `llama.cpp` dependencies to `crates/mojiroku-core`. Both runtimes export ggml symbols; the binary links but Whisper returns zero segments. Keep `llama.cpp` isolated in `crates/mojiroku-llm` ([ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)). The same holds for `transcribe.cpp`, which stays in `crates/mojiroku-stt` (ADR-0066).

### Calls into C++

Wrap every new `whisper-rs` or `sherpa-onnx` call in `mojiroku_core::ffi_guard::guard` ([ADR-0021](./docs/decisions/ADR-0021_FFI例外シールドと重処理直列化.md)). Only a C++ catch block can turn native exceptions into an error; uncaught C++ exceptions abort Rust processes despite `catch_unwind`.

Serialize transcription, speaker detection, and local summaries with `HEAVY_ML_JOB` so 16 GB Macs do not exhaust RAM or swap. Choose the correct helper to avoid missing or duplicate notifications.

- Direct Tauri commands call `commands::acquire_heavy_job` (reports `stage="queued"`).
- The background worker (`src-tauri/src/jobs.rs`) calls `commands::acquire_heavy_job_permit` (emits its own `job://update`).

### Transcript timing

`state.full()` bypasses built-in VAD. Extract speech with `WhisperVadContext`, transcribe the trimmed PCM, and remap timestamps to the original timeline so captions do not drift ([ADR-0008](./docs/decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)).

### GitHub Actions in a public repository

- Never use `pull_request_target` (prevents fork code from accessing secrets).
- Never register a self-hosted runner here or use its label in `runs-on`; use literal GitHub-hosted labels (the shared review workflow expression is the only allowlisted exception).
- Pass `github_token: ${{ secrets.GITHUB_TOKEN }}` to `anthropics/claude-code-action` in `claude-code-review.yml` (the App token silently skips reviews when the workflow differs from `main`). This public repo cannot call private reusable workflows; fix the shared workflow first, then copy here.
- Use job-level `if:` rather than workflow-level `paths:` or `branches:` on required PR checks so skipped jobs still report status. Push-only deployments such as `deploy-landing.yml` can filter at workflow level.
- Scope secrets (`MOJIROKU_APPLE_*`, updater keys, Cloudflare/publishing tokens) to the exact steps that need them, never job-wide, and pin every remote action (`uses:`) by full commit SHA (or Docker images by `@sha256:` digest).

## Verification

- Verify performance and hardware claims on real audio and devices before stating them, and test quality on real meetings.
- After correcting the same problem twice, add a test or a check to `scripts/ci/check-pitfalls.sh` (#168; currently checks `llama.cpp` and `transcribe.cpp` dependencies including dev dependencies, Whisper and `sherpa-onnx` caller allowlist, forbidden PR triggers, exact GitHub-hosted runner labels, action SHAs, Docker image digests, and public-repo operational names).
- Update `frontend/e2e/feature-map.json` and `frontend/e2e/fake-backend.ts` whenever adding screens, interactions, or Tauri invoke commands (#172). Native menu bar, notification, and microphone behavior is outside browser coverage.

### Issue agent (#173)

`.github/workflows/agent.yml` lets Claude handle issues by owners, members, or collaborators labeled `agent:auto` (writers and the triage job can apply the label; device-dependent work gets `needs-device` and stays out of automation). It opens a PR from `agent/issue-<number>` into `develop`, waits for both CI and review, repairs failed CI and P0 or P1 findings (up to three repairs total), and marks remaining problems `agent:blocked` for human review. Tests cover author checks in `scripts/agent/gate.py` and `context.py`; `scripts/agent/check_diff.py` enforces `protected_paths` and diff size limits from `scripts/agent/policy.json`. Issue events run the workflow from `main`, so changes take effect after merging there.

`scripts/agent/merge_gate.py` enforces ADR-0049 auto-merge rules (target `develop` only, at most 300 changed lines, no protected paths or `needs-device`, green CI, complete review with no open P0 or P1, issue kept open). Open P2 findings stay on the merged PR; `scripts/agent/open_findings.py` lists them before a release. Set `AGENT_AUTO_MERGE=off` to pause auto-merges.

## License

AGPL-3.0-or-later ([ADR-0027](./docs/decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md)). Contributors must agree to the [CLA](./CLA.md). Document third-party licenses in [NOTICE](./NOTICE); never add code with an unknown license.

## Further reading

- [Contributing (branches, commits, tags, PRs)](./docs/CONTRIBUTING.md)
- [Documentation index](./docs/README.md)
- [Architecture decision records](./docs/decisions/README.md)
