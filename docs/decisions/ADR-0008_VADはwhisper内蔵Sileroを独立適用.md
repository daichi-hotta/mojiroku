# 0008. Run whisper.cpp's Silero VAD separately because state.full() bypasses it

- Status: Accepted, implements ADR-0007 and revises Silero VAD in spec §§2 and 6
- Date: 2026-06-24

> [ADR-0031](./ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md) (2026-09-05) adds 1 s of silence between non-adjacent spans and returns an empty
> transcript when VAD finds no speech, replacing the raw PCM fallback.

## Context

Phase 1a must suppress hallucinations such as “Thank you for watching” during silence
(ADR-0007). The spec proposed Silero through sherpa-onnx, scheduled only for Phase 2
diarization (ADR-0004). whisper-rs 0.16 already exposes whisper.cpp's ggml Silero VAD.

1. Integrated VAD uses `FullParams::enable_vad` and `set_vad_model_path` in `whisper_full`.
2. Standalone `WhisperVadContext` detects speech spans and the caller slices the audio.

Source inspection ruled out the simpler integrated path. In whisper-rs 0.16
`src/whisper_state/mod.rs`, `WhisperState::full()` calls `whisper_full_with_state`
directly. That function (`src/whisper.cpp` line 6792) ignores `params.vad`. Only
`whisper_full` and `whisper_full_parallel` filter audio before calling it (lines 7749
and 7777). Enabling VAD therefore has no effect through `state.full()`.

## Decision

- In `stt`, use `WhisperVadContext` to detect speech, remove silence and pass the
  filtered PCM to `state.full()`.
- Download `ggml-silero-v5.1.2.bin` from `ggml-org/whisper-vad` on first use.
  Continue without VAD if the download fails.
- Map filtered segment times back via `stt::filtered_ms_to_original`. At a boundary,
  choose the next span for starts and the previous span for ends. This avoids jumping
  over gaps at the end and keeps mapped times nondecreasing in unit tests.
- Defer the heavy sherpa-onnx dependency until Phase 2 as planned in ADR-0004.

## Consequences

Reusing Whisper's ggml avoids extra ONNX Runtime dependencies and the collision in ADR-0007.
Real audio confirmed fewer silence hallucinations. We maintain timestamp mapping ourselves.
Two limitations arise from Whisper segmentation and padding even when mapping is correct.

- Whisper can merge speech across removed silence, starting a segment too early and
  extending its apparent duration. In one `[38.5s-52.5s]` example the text came after
  silence but the start preceded it. Split at VAD boundaries if seeking about 12 s early
  becomes a real problem. The beta leaves this open.
- With gaps below `2 × VAD_PAD_MS = 400 ms`, overlapping padding can break monotonicity.
  Adjust if observed in practice.

In Phase 2 revisit combining diarization speech detection and VAD in one pass.
Keep `vad::Vad` and `vad::SpeechSpan` for that possibility.

## Alternatives

Integrated `enable_vad` would work through the non-state `WhisperContext::full`, but
whisper-rs uses state for segment iteration. Switching brings little benefit. Introducing
sherpa-onnx now adds unnecessary weight.
