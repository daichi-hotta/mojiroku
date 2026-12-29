# App E2E check (CI)

The `macos mic` and `macos meeting` jobs in `.github/workflows/ci.yml` start the built app on a
GitHub-hosted macOS runner and use it the way a person does. The two parts run side by side on two
runners (`eval/app/run.py --part mic` and `--part meeting`). Both unpack and verify the
same ad-hoc signed app from the `macos bundle` job. The independent `macos checks` job
runs Clippy and the workspace tests. The required `macos` check verifies the results
against the plan, including intentional skips. The app test runs the real UI and reads
saved results. The browser suite uses a fake backend.

| Step | How | Fails when |
|---|---|---|
| Move the data of the old bundle ID | Before the start the script gives the data folder its name of v0.13.0 and earlier (ADR-0079) | The app does not open its database in the new folder within 2 min, or the settings or the link at the old name are missing |
| Start a microphone recording | `axdrive` presses the Home card 「対面・ひとりで」 through the accessibility tree | The button never appears or recording does not start |
| Leave and come back | `axdrive` presses 「履歴」 in the sidebar, then the sidebar's 「録音中」 | The recording screen stays, or 「録音中」 does not lead back to it |
| Speak | `afplay` plays 3 joined FLEURS ja clips into BlackHole, the default input and output | |
| Stop and save | `axdrive` presses 「停止して保存」 | No recording saved within 300 s of Stop, the job fails, or no transcript within 15 min |
| Check the transcript | Read `segments` from `mojiroku.db` and score it with `eval/stt/metrics.py` | Empty, or CER over 0.25 (the limit from `eval/pipeline/`) |
| Make minutes | `axdrive` opens the 「議事録」 tab and presses 「議事録を作成」 | No `minutes` summary within 20 min, or it is empty |
| Live transcript after the minutes (mic part) | The same meeting steps, started after the minutes; the script stops once the meeting is saved | No live transcript saved: live Whisper must still run after an offline transcription and a summary, which share the heavy-job permit with it |
| Record a meeting (meeting part) | `axdrive` presses 「新しい録音」 in the sidebar, then the Home card 「オンライン会議」; `afplay` plays the clips into BlackHole 16ch | The meeting does not start (for example no screen-recording access) |
| Stop and save | `axdrive` presses 「停止して保存」 | No recording saved within 300 s of Stop, the job fails, or no transcript within 25 min |
| Check the meeting | Read `recordings`, `segments` and `live_captions` for the meeting | No microphone track kept, more than 15 s saved beyond the time between Start and Stop, CER over 0.25, no segment with a speaker, a segment attributed to the user, or no live transcript |

With `--crosstalk` (the Signed build, see below) one more check follows:

| Step | How | Fails when |
|---|---|---|
| Save a short meeting | Start a meeting, play one clip as the other side, 「停止して保存」 | No recording saved, or it lacks either track |
| Stop its transcription | `axdrive` presses 「やめる」 and, for a running job, 「中断する」 | The job ends as anything but canceled |
| Replace the tracks | Wait until the app keeps both as FLAC (ADR-0090), then put two prepared files in their place (`eval/app/crosstalk.py`) | A track is missing, or still a WAV file after 60 s |
| Transcribe them | `axdrive` presses 「文字起こしする」; the app runs its own meeting transcription | No transcript within 40 min, or the job fails |
| Check the crosstalk filter | The app's `meeting crosstalk` log line and the saved segments | own voice `unknown`, `dropped` 0, a segment of the user's during the other side's turn, or a CER over 0.25 for either side |

Screenshots of each step, the app's log, the transcript and the minutes are uploaded as the
`app-e2e-mic` and `app-e2e-meeting` artifacts of the run (`app-e2e-signed` in the Signed build).

## Which PRs run it

The scope job checks both paths of every rename against `scripts/ci/app_e2e_scope.py`.
An empty diff, an unknown path, a PR to main, or a run outside a PR selects full coverage.

| Mode | Example | Checks |
|---|---|---|
| none | docs or landing page | Linux script tests, frontend build and browser tests, landing build for landing changes |
| browser | CSS or History | Same Linux and browser checks |
| build | MCP or calendar code | Also Rust, Linux speech pipeline, macOS tests and app signature |
| full | recording controls, translations, shared code | Also both macOS recording flows |

The Signed build (`signed.yml`, job `app-e2e`) runs the microphone part, the meeting part and the
crosstalk check one after another on one runner, on the notarized app installed from the .dmg.

For PRs to develop the ad-hoc bundle enables `ci-small-summary`. The mic test downloads
the pipeline's hash-pinned 0.5B fixture and sets `MOJIROKU_CI_SMALL_SUMMARY=1`. The
minutes prompt, sidecar, database and subsequent live transcription run as usual.
Pushes, manual runs and PRs to main exercise the product model selection and download.
The full pipeline also checks both production tiers before release and weekly.
See [ADR-0052](../../docs/decisions/ADR-0052_CI_scope_and_recording_checks.md).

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

While the first clip speaks, the script pauses `afplay` for 0.1 s. macOS then often delivers exact zeros instead
of its sound for the rest of the recording, and the app has to turn the captured sound off and on (ADR-0078). If it
does not, most of the text is missing and the CER is far over the limit. Before the app could do that, a stall of
the virtual machine did the same about once in 20 runs. The step “Sound after the player's pause” shows how often
the app did it and where the saved track holds zeros.

Run alone, the meeting part has no microphone recording before it that downloads Whisper, and
the live transcript needs Whisper on disk when the meeting starts. On a model-cache miss the job
therefore downloads the live models first (`crates/mojiroku-core/examples/fetch_live_models.rs`).

The meeting length check came from this test. Stop used to wait for a live Whisper call that was
already running before it stopped the two tracks. On the runner that call then took minutes, so a
54-second meeting was saved as 4 minutes, and its transcript then took over 25 minutes
(2026-12-18). `stop_meeting_recording` now stops the tracks first. The live transcript is checked
only for being there, and its CER is printed but not limited: until the thread counts were fixed on
2026-12-24 (see "Speed on the runner") it fell far behind the audio, with one line for 46 s of
speech. The first run after that had five lines and a CER of 0.034. Add a limit once more runs
confirm it.

The microphone stays silent on purpose. A probe on 2026-12-18 showed that ScreenCaptureKit records
what any process plays, whatever the output device: audio written into BlackHole 2ch to reach the
microphone also came back on the system track. So the runner cannot give the two tracks different
voices.

Two more probes on 2026-12-20 found no way around it. Audio played as root, as another user,
through `launchctl asuser` and as a launchd daemon all came back on the system track, as did
audio played on channels 3 to 16 of BlackHole 16ch (ScreenCaptureKit mixes every channel of a
process's output). Only the app's own process is left out (`excludesCurrentProcessAudio`).

## Crosstalk check

The filter of ADR-0050 needs the user's voice on the microphone alone and the other side's
voice both on the system track and, far quieter, on the microphone. Since the runner cannot
record that, `--crosstalk` lets the app save a real meeting and then gives it prepared tracks
(`eval/app/crosstalk.py`): on the microphone the user's 4 clips at -24 dBFS, 2.5 s apart (the
filter needs 3 own-voice segments, and Whisper may join two clips), then the other side's 2
clips 20 dB lower; on the system track silence during the user's turn, then the other
side's clips at -24 dBFS. Both are 16 kHz mono and aligned; the recording's real `mic_offset_ms`
(tens of milliseconds) stays. Pressing 「文字起こしする」 runs the same job as after any meeting:
Whisper on both tracks, the crosstalk filter, the merge and speaker separation. The capture
itself is checked by the meeting part. It needs 6 clips, so the Signed build downloads
`--limit 6`; the other parts use the first 3, the same clips as with `--limit 3`.

## Speed on the runner

The runner is a virtual machine with 3 cores and 7 GB of memory, so the app picks the 4B summary
model. Its Metal is slow: llama-bench measured 2.6 generated tokens/s with Metal and 6.7 with
the CPU only (three threads, `-t 3`), and with Metal the minutes did not finish in 20 minutes. The job therefore sets
`MOJIROKU_LLM_GPU_LAYERS=0`, which the summary sidecar reads to keep every layer on the CPU.
The CI app step sets `MOJIROKU_WHISPER_CPU_ONLY=1` for live and offline Whisper.
With virtual Metal the 46 s microphone sample took about 6 minutes to transcribe.
The two times from the app, 20 and 6 minutes, are from before 2026-12-24. Until then the voice
detection and the summary sidecar each ran four CPU threads, which block one another on 3 cores:
the voice detection alone took over four minutes for 46 s of audio. It now uses one thread, and the
sidecar at most one per core. On the CPU, the transcript of the microphone sample then took 49 s
instead of 369 s, and the minutes with the small summary model 22 s instead of 183 s.
Compare the step times in the job summary using the same clips and CER threshold.
Local runs default to Metal. The meeting test selects BlackHole 16ch before recording
starts and restores the microphone loopback output after the test, including on failure.

## Data

Only public data is used: the FLEURS clips listed in `eval/pipeline/README.md` (CC BY 4.0). The
app downloads its own models on the first run from the pinned URLs in
`crates/mojiroku-core/src/models/mod.rs`, and the job caches them.

## Run locally

On a Mac with BlackHole 2ch as the default input and output (and BlackHole 16ch installed for the meeting part), after building the bundle as the `macos bundle` job does
(`APPLE_SIGNING_IDENTITY=- npm run tauri build -- --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'`).
The script writes `settings.json` in the app's data folder, so use a test account, not your own.

```bash
swiftc -O eval/app/axdrive.swift -o /tmp/axdrive
python3 eval/stt/download.py --limit 3 --cache /tmp/fleurs
python3 eval/app/run.py --app target/release/bundle/macos/mojiroku.app/Contents/MacOS/mojiroku --axdrive /tmp/axdrive \
  --manifest /tmp/fleurs/fleurs-test-3.json --max-cer-ja 0.25 --meeting-output "BlackHole 16ch" --work /tmp/app-run
```

Without `--part` the script runs the microphone part and then, with `--meeting-output`, the full
meeting in the same app. `--crosstalk` adds the crosstalk check after them; it needs a manifest
from `download.py --limit 6`, and `--part none --crosstalk` runs it alone. `--part mic` with `--meeting-output` ends with the short live-transcript
meeting instead. `--mic-output` names the output that loops back into the microphone (default BlackHole 2ch), and
`--row-timeout` how long Stop may take to save the recording (default 300 s).
The meeting part (`--meeting-output`) also needs `brew install switchaudio-osx` and BlackHole 16ch.
The terminal that runs it needs Accessibility and Microphone access in System Settings, and Screen
Recording access for the meeting part.
