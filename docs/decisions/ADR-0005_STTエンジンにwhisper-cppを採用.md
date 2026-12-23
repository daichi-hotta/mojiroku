# 0005. Use whisper.cpp through whisper-rs for speech recognition

- Status: Accepted
- Date: 2026-06-24

## Context

Japanese transcription requires large-v3 quality at practical speeds. The original choice,
Python's faster-whisper, uses CTranslate2. Its GPU advantage applies to NVIDIA hardware.
On Apple Silicon it uses Accelerate on the CPU and rejects `device="mps"` with
`ValueError: unsupported device mps`. That invalidates the assumption of Metal acceleration.

whisper.cpp supports Core ML and Metal and can process large-v3 at roughly ten times real time
on M-series chips. It shares the ggml ecosystem with llama.cpp ([ADR-0003](./ADR-0003_MLをRust単一ランタイムに集約.md)).

## Decision

Choose **whisper.cpp** with the `whisper-rs` bindings for Metal acceleration.

## Consequences

Native acceleration and a common ggml stack make transcription practical and remove torch
and CTranslate2 from the package. Word timestamps, VAD and speaker alignment take more work
than with faster-whisper. Phase 2 must budget for merging whisper.cpp segment and word
timestamps with sherpa speaker turns ([spec](../engineering/spec.md) §6).
