# ADR-0090: Keep the tracks of a meeting as FLAC

- Date: 2026-12-29
- Status: Accepted
- Related: amends [ADR-0023](ADR-0023_録音PCMのspool化.md)

## Context

A meeting leaves three WAV files: the microphone, the system audio, and a mix of both for playback. With a
microphone that gives 48 kHz mono, an hour takes about 1.04 GB (3 × 48,000 samples × 2 bytes × 3,600 s). Another
microphone gives its own rate and channels. The two tracks are read again only
for a new transcript, for telling speakers apart and for an export.

FLAC keeps every sample. A public conversation of 11 minutes, brought to 48 kHz, takes 24% of its WAV size, and
53% with white noise over it as a stand-in for a real microphone. An hour then takes about 0.5 to 0.7 GB with
the playback file.

## Decision

- **Record as WAV, make the tracks smaller later.** A WAV file survives a crash (ADR-0023).
- **The job worker does it while it has nothing to do** and nothing is recorded (`smaller_tracks.rs`), one track
  at a time. A job that comes in or a recording that starts stops the work, which starts again later: the worker
  looks again after each job and every five minutes. In the cloud container one core took
  5.4 s for 11 minutes, with the check.
- **The WAV file goes last.** The FLAC file is written under another name, read back with another library
  (Symphonia) and compared with the WAV file sample by sample. Only then it takes the place. On any error the WAV
  file stays, and the app tries again after its next start.
- **Recordings from before this change too.** They are where the space is.
- **An export is still a WAV file.**

## Alternatives

- AAC or Opus: much smaller, but a new transcript would hear another sound than the first one.
- The playback file as FLAC too: it would save more, but seeking in it has to be tried in the web views of macOS
  and Windows first.
- A setting: nothing gets lost, so there is nothing to choose.

## Consequences

- A version from before this change does not find the FLAC tracks: after going back to it, a meeting can be played and
  read, but not transcribed again.
- Making a track smaller needs free space for its WAV file and 1 GiB more. With less, the app looks again after five
  minutes.
