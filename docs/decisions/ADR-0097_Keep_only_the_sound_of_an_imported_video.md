# ADR-0097: Keep only the sound of an imported video

- Date: 2026-12-30
- Status: Accepted
- Related: [ADR-0090](ADR-0090_Keep_the_tracks_of_a_meeting_as_FLAC.md)

## Context

Zoom, Teams and Google Meet save a meeting as MP4, and macOS records the screen as MOV. The app refused these files. It
keeps a copy of every import, and an hour of video can take gigabytes, while the app never shows a picture.

## Decision

- **MP4, M4V and MOV files can be imported, and only their sound is kept.** The file of the user stays as it is.
- **AAC sound moves into an M4A file without being encoded again** (`audio/video.rs`). The transcription reads the same
  bytes as in the video, and the player can jump to a line. Other sound that Symphonia can decode, such as PCM, becomes a
  WAV file.
- **The first sound track is taken.** A video without one that the app can read is refused with a message of its own.

## Alternatives

- Copy the whole video: gigabytes that nobody can see in the app.
- Always write WAV or FLAC: an hour of WAV in stereo at 48 kHz takes about 690 MB, often more than the video.
- Write bare AAC frames (ADTS): such a file has no index, so a player estimates where a time is.
- Use AVFoundation: it is not there on Windows.

## Consequences

- Sound that starts later than the picture starts at zero in the app.
- With one track for each person, as some recorders make, only the first is transcribed.
- Like other imported M4A files, the audio cannot be changed in part ([ADR-0095](ADR-0095_Remove_a_passage_by_silencing_it.md)).
- WebM and MKV are still refused: Symphonia 0.5 cannot decode Opus, which they mostly have.
