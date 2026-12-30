# ADR-0078: Turn the captured sound off and on when the sound of a meeting breaks off

- Date: 2026-12-25
- Status: Accepted
- Amends: [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md) (the stream was set up once per meeting)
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

So a moment of high load can cost the rest of a meeting. This was measured on virtual machines only. Nobody has
checked how often it happens on a real Mac, but reports of streams and process taps that deliver zeros while other
apps play are known there too ([1](https://developer.apple.com/forums/thread/825780)).

### What brings the sound back

The player was paused for 0.1 s in the middle of a recording, and then one remedy was tried:

| Remedy | Small test program | mojiroku itself |
| --- | --- | --- |
| Turn `capturesAudio` of the running stream off and on (`updateConfiguration`) | 4 of 4 | **2 of 2** |
| Turn `excludesCurrentProcessAudio` off and on | 4 of 4 | not tried |
| Open a second stream beside the first, at once or 2 s later | 43 of 43 | 0 of 6 |
| Stop the stream, then open a new one | 4 of 4 | 0 of 2 |
| Stop the same stream and start it again | 4 of 4 | 0 of 2 |
| Update the content filter, change the sample rate | 0 of 8 | not tried |
| Nothing | 0 of 4 | 0 of 2 |

Why a new stream helps in a small program but not in the app is not known. A first version of this change opened
one. In the app it noticed every loss, opened 22 streams in one long meeting, and stayed silent. So a remedy counts
only when it was seen to work in the app.

With the final version, one meeting of 11 minutes on a CI Mac (macOS 26) had eleven pauses of 0.1 or 0.3 s, of the
player, `coreaudiod`, BlackHole's driver, `replayd` or everything at once, one of them in a silence of 70 s. The
sound came back after each. Nothing was checked on a real Mac.

## Decision

Watch the captured samples (`src-tauri/src/audio/capture_loss.rs`). When the sound breaks off, turn `capturesAudio`
of the running stream off and on again:

| Sign | Off and on after |
| --- | --- |
| Exact zeros after sound that was cut off: in its last 5 ms over -60 dBFS, and over half as loud as in its last 20 ms | 0.5 s |
| Exact zeros after sound that faded | 3 s |
| Ten or more short holes of exact zeros within a second, next to a loud sample | at once |
| Exact zeros go on, for example nobody has spoken yet | every 30 s |

While there is sound, this happens at most once in 10 s.

The 5 ms are from 2026-12-30. Until then only the very last sample before the zeros counted, and loud sound passes
through zero all the time. In 3 of 13 runs of the meeting test the app waited 3 s though the clip has noise of -34
dBFS in all its pauses, and one of them failed. By chance that would be 1 in 50, so something quiet must often stand
between the sound and the zeros. What, is not known yet: the app now writes to its log how loud the sound was before
a repair, and the test prints that. A straight fade has a quarter of the level in its last 5 ms, so it is no cut.

It takes about 0.1 s, in which no blocks come. The time stamps of the blocks tell how long the gap was, and it is
filled with zeros, so the system track keeps its length and stays in step with the microphone. The two calls run on
a thread of their own, because they wait for macOS: neither the recording nor Stop may hang on them. If the first
call fails, it is tried five times. If the second call fails, it is repeated until it works or the recording ends,
because the stream has no sound in between.

The meeting test in CI pauses the player for 0.1 s in the first clip, so it fails when the app does not get the
sound back.

## Options not taken

- **Always run two streams.** Both lose the sound at the same moment.
- **Turn the sound off and on at fixed times.** With every 30 s, up to 30 s are lost each time, and each time cuts a
  hole into good sound.
- **Core Audio process taps instead of ScreenCaptureKit.** The report above describes the same fault for them.
- **Retry the CI job.** It hides a fault that users can meet.

## Consequences

- What was said between the fault and the repair is lost: 0.7 to 0.9 s in each of the nine pauses of that meeting that
  broke off speech.
- An app that sends exact zeros in its pauses causes repairs that are not needed: in pauses over 3 s, and over 0.5 s
  when it cuts the sound off without a fade, as a hard noise gate does. At most one in 10 s, and each costs what is
  said in its 0.1 to 0.2 s. A real fault in the 10 s after one waits until they are over.
- When one of two apps that play at the same time is lost, the sound of the other hides it.
- Sound that the player itself did not play cannot be brought back.
