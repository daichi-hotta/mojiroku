# ADR-0078: Open a fresh capture stream when the sound of a meeting breaks off

- Date: 2026-12-25
- Status: Accepted
- Amends: [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md) (one stream recorded the whole meeting)
- Related: [ADR-0023](ADR-0023_録音PCMのspool化.md),
  [ADR-0052](ADR-0052_CI_scope_and_recording_checks.md)

## Context

The `macos meeting` job in CI failed about once in 20 runs with speech missing from the transcript. The saved
recording had the right length, but from some moment on the other side was gone. The code of those pull requests
had nothing to do with it.

Fifty meetings recorded one after the other on two CI Macs, each beside a second ScreenCaptureKit stream of a
separate program, caught it twice (2026-12-25, macOS 26). Both streams lost the same pieces, so it was not the
app's own code. At that second the system log showed the player, `replayd`, `coreaudiod` and the app all skipping
audio cycles (`skipping cycle due to overload`): the virtual machine had stood still for 50 to 100 ms.

Then the programs were paused on purpose (`kill -STOP`, 0.1 or 0.3 s) while noise played:

| Paused | Sound lost afterwards | |
| --- | ---: | --- |
| the player, `coreaudiod`, or everything | 30 of 32 | on BlackHole 16ch and on Apple's own virtual sound device |
| BlackHole's driver | 6 of 6 | |
| `replayd` | 1 of 10 | |
| Apple's driver process | 0 of 4 | |
| nothing | 0 of 2 | |

- The loss stays. The callbacks keep coming on time, but hold exact zeros, or short pieces of sound between
  holes of exact zeros.
- It ends when the player starts its output again. In a call that may not happen until the call ends.
- A stream opened while the old one was broken had the full sound in 54 of 54 cases.

So a moment of high load can cost the rest of a meeting. This was measured on virtual machines only. Nobody has
checked how often it happens on a real Mac, but reports of streams and process taps that deliver zeros while other
apps play are known there too ([1](https://developer.apple.com/forums/thread/825780)).

## Decision

Watch the recorded samples (`src-tauri/src/audio/capture_loss.rs`) and change over to a fresh stream when the sound
breaks off:

| Sign | Fresh stream after |
| --- | --- |
| Exact zeros right after a loud sample (over -60 dBFS): cut off, not faded | 0.5 s |
| Exact zeros after sound that faded | 3 s |
| Ten or more short holes of exact zeros within a second, next to a loud sample | at once |
| Exact zeros go on, for example nobody has spoken yet | every 30 s |

While there is sound, at most one fresh stream is opened in 10 s.

The new stream opens on a thread of its own beside the old one and takes over with its first block. The time stamps
of both streams decide where the block belongs: a gap is filled with zeros, an overlap is dropped. The system track
therefore keeps its length and stays in step with the microphone, and a false alarm costs nothing that can be heard.
If the new stream does not open or deliver, the old one goes on.

The meeting test in CI pauses the player for 0.1 s in the first clip, so it fails when the app does not get the
sound back.

## Options not taken

- **Always run two streams.** Both lose the sound at the same moment.
- **Open a fresh stream at fixed times.** With every 30 s, up to 30 s are lost each time.
- **Core Audio process taps instead of ScreenCaptureKit.** The report above describes the same fault for them.
- **Retry the CI job.** It hides a fault that users can meet.

## Consequences

- What was said between the fault and the takeover is lost: MEASURED_LOSS.
- An app that sends exact zeros in every pause causes a fresh stream for pauses over 3 s. MEASURED_COST
- When one of two apps that play at the same time is lost, the sound of the other hides it.
- Sound that the player itself did not play cannot be brought back.
