# ADR-0091: Record silence during a pause

- Date: 2026-12-29
- Status: Accepted
- Related: [ADR-0023](ADR-0023_録音PCMのspool化.md), [ADR-0090](ADR-0090_Keep_the_tracks_of_a_meeting_as_FLAC.md)

## Context

A break or a private talk could be kept out of a recording only by stopping it, which splits a meeting in two.
A meeting has two tracks from two devices, live captions that read both, saved translations and language switches.
All of them count time from the first sample.

## Decision

- **The capture goes on, and silence takes the place of the sound** in `SharedPcm::push`, the one place through
  which the sound of the microphone and of the computer goes. The sound of a pause reaches neither the disk nor the
  live captions.
- **The clock goes on too.** The times in the transcript are those of the meeting, and playback has a silent part.
- **A pause is easy to see**: a line on the page of the recording, and the sidebar on every page says 「一時停止中」. After
  ten minutes, and every ten minutes after that, a notification reminds of it, because a forgotten pause loses the
  rest of a meeting.

## Alternatives

- Stop the devices and start them again: both tracks would need a new start offset for every pause, and starting can
  fail in the middle of a meeting.
- Cut the pause out of the files: every saved time would have to be moved.

## Consequences

- Code that holds sound back before `SharedPcm::push` must silence it on its own, or it comes out after the pause. On
  Windows the timeline that mixes the output devices does so (`system_audio/loopback.rs`).
- macOS shows its sign for a microphone in use also during a pause.
- A pause takes space until the tracks are FLAC. The file for playback keeps it.
