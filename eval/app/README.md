# App E2E check (CI)

The last steps of the `macos` job in `.github/workflows/ci.yml` start the built app on a
GitHub-hosted macOS runner and use it the way a person does. This is the only check that runs the
app itself: `eval/pipeline/` runs the same models from the command line, and `frontend/e2e/` runs
the screens against a fake backend.

| Step | How | Fails when |
|---|---|---|
| Start a microphone recording | `axdrive` presses 「マイクで録音」 through the accessibility tree | The button never appears or recording does not start |
| Speak | `afplay` plays 3 joined FLEURS ja clips into BlackHole, the default input and output | |
| Stop and transcribe | `axdrive` presses 「停止して文字起こし」 | The job fails, or no transcript within 15 min |
| Check the transcript | Read `segments` from `mojiroku.db` and score it with `eval/stt/metrics.py` | Empty, or CER over 0.25 (the limit from `eval/pipeline/`) |
| Make minutes | `axdrive` presses 「議事録を作成」 on the recording | No `minutes` summary within 20 min, or it is empty |

Screenshots of each step, the app's log, the transcript and the minutes are uploaded as the
`app-e2e` artifact of the run.

## Why the runner allows this

Checked on `macos-26` (macOS 26.7, image of 2026-12) by a probe run on 2026-12-16:

- SIP is off and `sudo` needs no password, so the BlackHole driver installs; restarting
  `coreaudiod` loads it without a reboot.
- The image's TCC database grants microphone, screen recording and accessibility access to the
  runner's own processes. The app is started from the job's shell, so it inherits those grants
  and no permission prompt appears. A recording through BlackHole came back with sound.
- ScreenCaptureKit also works there (`CGPreflightScreenCaptureAccess` is true and one display is
  shared). Meeting mode is still left out of this check for now: it records system audio of other
  apps, which needs a second audio source next to the microphone. That is a follow-up.

## Speed on the runner

The runner is a virtual machine with 3 cores and 7 GB of memory, so the app picks the 4B summary
model. Its Metal is slow: llama-bench measured 2.6 generated tokens/s with Metal and 6.7 with
the CPU only, and with Metal the minutes did not finish in 20 minutes. The job therefore sets
`MOJIROKU_LLM_GPU_LAYERS=0`, which the summary sidecar reads to keep every layer on the CPU.
Whisper still runs on Metal; a 46 s recording takes about 6 minutes to transcribe.

## Data

Only public data is used: the FLEURS clips listed in `eval/pipeline/README.md` (CC BY 4.0). The
app downloads its own models on the first run from the pinned URLs in
`crates/mojiroku-core/src/models/mod.rs`, and the job caches them.

## Run locally

On a Mac with BlackHole as the default input and output, after building the bundle as the `macos` job does
(`APPLE_SIGNING_IDENTITY=- npm run tauri build -- --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'`).
The script writes `settings.json` in the app's data folder, so use a test account, not your own.

```bash
swiftc -O eval/app/axdrive.swift -o /tmp/axdrive
python3 eval/stt/download.py --limit 3 --cache /tmp/fleurs
python3 eval/app/run.py --app target/release/bundle/macos/mojiroku.app/Contents/MacOS/mojiroku --axdrive /tmp/axdrive \
  --manifest /tmp/fleurs/fleurs-test-3.json --max-cer-ja 0.25 --work /tmp/app-run
```

The terminal that runs it needs Accessibility and Microphone access in System Settings.
