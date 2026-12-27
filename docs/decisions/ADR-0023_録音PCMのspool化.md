# 0023. Spool PCM to disk while recording

- Status: Accepted
- Date: 2026-07-05

See [ADR-0017](./ADR-0017_会議モードのシステム音声キャプチャ.md) for dual tracks and [ADR-0021](./ADR-0021_FFI例外シールドと重処理直列化.md) for memory-related crashes.

## Context

Both mic and system capture held all PCM in `Vec<f32>`. Two hours at 48 kHz f32
cost about 1.4 GB per track, plus several GB of temporary playback buffers on stop.
On 16 GB machines this risks swap freezes and allocation failures like those in
v0.3.0. The FFI guard cannot prevent memory growth during capture.

## Decision

Append audio to WAV files periodically to bound memory.

- In `src-tauri/src/audio/spool.rs`, `SharedPcm` keeps an absolute base index so
  readers retain position across flushes. Callbacks only push samples. The hound
  writer `WavSpoolWriter` updates the header at every flush. Even SIGKILL leaves
  a valid WAV through the last flush.
- In `mic.rs` and `system_audio.rs` replace `stop_rx.recv()` with a `recv_timeout(5s)`
  loop. Append and flush all but the last 30 seconds. On errors such as a full disk,
  record `StopInfo.spool_error`, discard the affected chunk and keep capturing to
  preserve partial results. Resident memory stays near 13 MB per track.
- Write `recordings/.spool/<session-uuid>-{mic,system}.wav` (`recordings/.recording-now/` since ADR-0079) on the same volume as
  the final files. On stop rename to `<id>.wav`, `<id>-mic.wav` or `<id>-system.wav`.
  Delete on cancel. Clean up the spool directory on startup in `lib.rs` setup.
- `live_stt` follows absolute indices with `snapshot_from`. If a flush overtakes it
  (`skipped`), drop its local buffer and realign at the tail. Losing a few preview
  seconds is acceptable. `KEEP_TAIL=30s` covers most slow Whisper ticks.
- Stream the playback mix in `audio/mix.rs`. Read tracks in chunks, convert to mono,
  resample with `ChunkResampler`, sum, clamp and write incrementally. Absolute indices
  and carry across chunks match `resample_linear_mono` bit for bit. Peak memory is
  a few MB.

## Verification

Random chunk splits match the batch resampler exactly. `write_mixed_wav` matches
the old pipeline byte for byte (two `to_playback_mono` calls, `mix_mono`, `write_wav`).
Tests cover `SharedPcm` flush and snapshot boundaries, split appends matching
`write_wav` and reading a partly flushed recording to approximate crash recovery.

## Consequences

The WAV data chunk still has a u32 byte limit. At 16-bit 48 kHz that means about
12.4 hours mono or 6.2 hours stereo. Overflow appears in `spool_error`.
The design assumes one process. Startup cleanup could delete another instance's
spool. As in ADR-0017, the original rough mix leaves offset and drift uncorrected.
Transcription uses the original per-track WAVs.
