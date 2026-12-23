# Phase 7 experiment on system audio and macOS permissions

This experiment tested whether an ad hoc build could capture the other side of a
Zoom, Google Meet or Teams call locally on macOS 26.5. It informed the timing of
the $99 Developer ID decision in ADR-0011. ADR-0017 records the results.

The Rust v8 `screencapturekit` binding built and linked. The remaining questions
were whether macOS would prompt for permission, whether callbacks would deliver
audible PCM after approval, and what would happen when a rebuild changed the code
directory hash. Silent failure after an update would rule out ad hoc distribution.

The harness uses a Screen handler and a 2×2 video stream. Expect Screen Recording
permission even though the app only keeps audio. If that permission is too broad
for meeting notes, test a Core Audio process tap for `kTCCServiceAudioCapture`.

## Files

- `src/main.rs` logs callback counts, actual format and RMS to
  `~/Desktop/mojiroku-spike-log.txt` and writes a mono WAV to
  `~/Desktop/mojiroku-spike-capture.wav`.
- `Info.plist` sets `NSScreenCaptureUsageDescription` and uses a separate bundle ID,
  `com.daichi0812.mojiroku-spike`, so the experiment has its own permissions.
- `package.sh` changes `build_tag` on every release build, packages the app and
  applies a fresh deep ad hoc signature. Each build has a different hash.
- An empty `[workspace]` in Cargo.toml keeps this project independent. Git ignores
  `target/` and `dist/`.

## Round 1. Check the prompt and audio

Run this on a Mac. Launch with `open` so LaunchServices attributes the permission
request to the app bundle. Play music or start a call immediately after launch.

```bash
cd spikes/meeting-audio
bash package.sh
open './dist/MojirokuSpike.app' --args 25
```

The first call to `get()` may prompt and then fail. In System Settings > Privacy &
Security > Screen & System Audio Recording, enable MojirokuSpike and run the
`open` command again. If neither the prompt nor the entry appears, use **+** to
add `spikes/meeting-audio/dist/MojirokuSpike.app`, enable it and retry.

```bash
cat ~/Desktop/mojiroku-spike-log.txt
afplay ~/Desktop/mojiroku-spike-capture.wav
```

Record the exact prompt, the named app (MojirokuSpike or Terminal), the settings
pane, whether manual addition was necessary and whether the permission seems
reasonable for meeting notes. Record the callback count, peak RMS and frames per
elapsed second. Check for audible remote speech. A pitch change may indicate a
sample rate mismatch.

## Round 2. Check permissions after a rebuild

Leave the permission enabled, rebuild and play audio again.

```bash
bash package.sh
open './dist/MojirokuSpike.app' --args 25
cat ~/Desktop/mojiroku-spike-log.txt
```

Record which outcome occurred.

- Capture works without another prompt.
- A new prompt appears and capture works after approval.
- The switch stays on but peak RMS is near zero. To recover, run
  `tccutil reset ScreenCapture com.daichi0812.mojiroku-spike`.

The first two outcomes allow an ad hoc beta under ADR-0011. The third means
bringing Developer ID signing forward under ADR-0017.

## Round 3. Optional compatibility checks

Try a real call in each supported client, especially Teams, with `--args 30`.
Check the WAV for remote voices. To see whether a free Apple Development
(Personal Team) identity preserves permissions, sign each build before repeating
round 2.

```bash
codesign --force --deep --sign "Apple Development: <you>" dist/MojirokuSpike.app
```

For production, keep capture in the main app's Rust process alongside `mic.rs`
in `src-tauri`. A standalone sidecar can lose permission attribution and disappear
from the privacy settings list on Tahoe. See ADR-0017.
