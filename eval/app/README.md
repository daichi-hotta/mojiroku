# App E2E check (CI)

The `macos mic` and `macos meeting` jobs in `.github/workflows/ci.yml` start the built app on a
GitHub-hosted macOS runner and use it the way a person does. The two parts run side by side on two
runners (`eval/app/run.py --part mic` and `--part meeting`), each with its own build of the bundle,
so a PR waits for the slower one, not for both in a row. The `macos` check passes when
`macos checks` (clippy and tests), `macos mic` and `macos meeting` all passed. This is the only check that runs the
app itself: `eval/pipeline/` runs the same models from the command line, and `frontend/e2e/` runs
the screens against a fake backend.

| Step | How | Fails when |
|---|---|---|
| Start a microphone recording | `axdrive` presses the Home card 「対面・ひとりで」 through the accessibility tree | The button never appears or recording does not start |
| Speak | `afplay` plays 3 joined FLEURS ja clips into BlackHole, the default input and output | |
| Stop and save | `axdrive` presses 「停止して保存」 | No recording saved within 300 s of Stop, the job fails, or no transcript within 15 min |
| Check the transcript | Read `segments` from `mojiroku.db` and score it with `eval/stt/metrics.py` | Empty, or CER over 0.25 (the limit from `eval/pipeline/`) |
| Make minutes | `axdrive` opens the 「議事録」 tab and presses 「議事録を作成」 | No `minutes` summary within 20 min, or it is empty |
| Live transcript after the minutes (mic part) | The same meeting steps, started after the minutes; the script stops once the meeting is saved | No live transcript saved: live Whisper must still run after an offline transcription and a summary, which share the heavy-job permit with it |
| Record a meeting (meeting part) | `axdrive` presses 「新しい録音」 in the sidebar, then the Home card 「オンライン会議」; `afplay` plays the clips into BlackHole 16ch | The meeting does not start (for example no screen-recording access) |
| Stop and save | `axdrive` presses 「停止して保存」 | No recording saved within 300 s of Stop, the job fails, or no transcript within 25 min |
| Check the meeting | Read `recordings`, `segments` and `live_captions` for the meeting | No microphone track kept, more than 15 s saved beyond the time between Start and Stop, CER over 0.25, no segment with a speaker, a segment attributed to the user, or no live transcript |

Screenshots of each step, the app's log, the transcript and the minutes are uploaded as the
`app-e2e-mic` and `app-e2e-meeting` artifacts of the run.

## Which PRs run it

The mic part takes about 18 minutes and the meeting part about 15, after a build of 6 to 13
minutes, so a PR whose files cannot reach the app skips both.
`scripts/ci/app_e2e_scope.py` holds that list and the job prints its choice in the run summary.
A renamed file counts under both its old and its new path.
Only steps are skipped, never a job, so every check is always reported. The mic part still
builds the bundle and checks its signature; the meeting part then has nothing to do.

| Run | App E2E |
|---|---|
| Push to develop or main, manual run | Microphone and meeting |
| PR whose every file is on `OUTSIDE_APP` in the script (the only source; today Markdown, `docs/`, `landing/`, `workers/`, `design/`, `spikes/`, `.editorconfig`, `.claude/`, issue templates, the agent's setup action, workflows other than `ci.yml`, `scripts/agent/` and `eval/diarization/`) | None |
| Any other PR, including `frontend/`, `vendor/`, `eval/pipeline/` and `eval/stt/` (the E2E imports from both), and files the list does not know | Microphone and meeting |

Frontend PRs run the meeting part too, because it presses the meeting screen's buttons by
their labels.

## Why the runner allows this

Checked on `macos-26` (macOS 26.7, image of 2026-12) by a probe run on 2026-12-16:

- SIP is off and `sudo` needs no password, so the BlackHole driver installs; restarting
  `coreaudiod` loads it without a reboot.
- The image's TCC database grants microphone, screen recording and accessibility access to the
  runner's own processes. The app is started from the job's shell, so it inherits those grants
  and no permission prompt appears. A recording through BlackHole came back with sound.
- ScreenCaptureKit also works there (`CGPreflightScreenCaptureAccess` is true and one display is
  shared).

## Meeting mode

In its own job (`--part meeting`), the script starts an online meeting from Home and plays the same clips through
a second loopback device, BlackHole 16ch, that nothing reads. ScreenCaptureKit records them as the
other side. It then checks the saved meeting: the transcript is within the CER limit, at least one
segment has a speaker, none is attributed to the user (「あなた」), and a live transcript was saved.

Run alone, the meeting part has no microphone recording before it that downloads Whisper, and
the live transcript needs Whisper on disk when the meeting starts. On a model-cache miss the job
therefore downloads the live models first (`crates/mojiroku-core/examples/fetch_live_models.rs`).

The meeting length check came from this test. Stop used to wait for a live Whisper call that was
already running before it stopped the two tracks. On the runner that call takes minutes, so a
54-second meeting was saved as 4 minutes, and its transcript then took over 25 minutes
(2026-12-18). `stop_meeting_recording` now stops the tracks first. The live transcript is checked
only for being there. On this machine it
falls far behind the audio (one line for 46 s of speech), so its CER is printed but not limited.

The microphone stays silent on purpose. A probe on 2026-12-18 showed that ScreenCaptureKit records
what any process plays, whatever the output device: audio written into BlackHole 2ch to reach the
microphone also came back on the system track. So the runner cannot give the two tracks different
voices, and the user's own voice in a meeting is left to the manual pre-release check
(`docs/operations/release-and-update.md`, section 3).

## Speed on the runner

The runner is a virtual machine with 3 cores and 7 GB of memory, so the app picks the 4B summary
model. Its Metal is slow: llama-bench measured 2.6 generated tokens/s with Metal and 6.7 with
the CPU only, and with Metal the minutes did not finish in 20 minutes. The job therefore sets
`MOJIROKU_LLM_GPU_LAYERS=0`, which the summary sidecar reads to keep every layer on the CPU.
The CI app step sets `MOJIROKU_WHISPER_CPU_ONLY=1` for live and offline Whisper.
With virtual Metal the 46 s microphone sample took about 6 minutes to transcribe.
Compare the step times in the job summary using the same clips and CER threshold.
Local runs default to Metal. The meeting test selects BlackHole 16ch before recording
starts and restores the microphone loopback output after the test, including on failure.

## Data

Only public data is used: the FLEURS clips listed in `eval/pipeline/README.md` (CC BY 4.0). The
app downloads its own models on the first run from the pinned URLs in
`crates/mojiroku-core/src/models/mod.rs`, and the job caches them.

## Run locally

On a Mac with BlackHole 2ch as the default input and output (and BlackHole 16ch installed for the meeting part), after building the bundle as the `macos mic` job does
(`APPLE_SIGNING_IDENTITY=- npm run tauri build -- --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'`).
The script writes `settings.json` in the app's data folder, so use a test account, not your own.

```bash
swiftc -O eval/app/axdrive.swift -o /tmp/axdrive
python3 eval/stt/download.py --limit 3 --cache /tmp/fleurs
python3 eval/app/run.py --app target/release/bundle/macos/mojiroku.app/Contents/MacOS/mojiroku --axdrive /tmp/axdrive \
  --manifest /tmp/fleurs/fleurs-test-3.json --max-cer-ja 0.25 --meeting-output "BlackHole 16ch" --work /tmp/app-run
```

Without `--part` the script runs the microphone part and then, with `--meeting-output`, the full
meeting in the same app. `--part mic` with `--meeting-output` ends with the short live-transcript
meeting instead. `--mic-output` names the output that loops back into the microphone (default BlackHole 2ch), and
`--row-timeout` how long Stop may take to save the recording (default 300 s).
The meeting part (`--meeting-output`) also needs `brew install switchaudio-osx` and BlackHole 16ch.
The terminal that runs it needs Accessibility and Microphone access in System Settings, and Screen
Recording access for the meeting part.
