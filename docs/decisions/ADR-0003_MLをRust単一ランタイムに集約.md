# 0003. Consolidate ML in Rust and remove the Python sidecar

- Status: Accepted (option B), partially revised by [ADR-0007](./ADR-0007_要約llamaを別バイナリsidecarに分離.md)
- Date: 2026-06-24

> **Correction** ([ADR-0007](./ADR-0007_要約llamaを別バイナリsidecarに分離.md)). Linking whisper.cpp and llama.cpp into one process breaks
> Whisper through ggml symbol collisions. Local summarization now runs in a separate
> Rust sidecar. Inference remains local, Python-free and free to run.

## Context

The original proposal used three runtimes. A Rust shell served a TypeScript frontend and
spawned a Python FastAPI sidecar for Whisper transcription, LLM summaries and pyannote
diarization over localhost HTTP. Freezing PyTorch with PyInstaller was the largest
delivery risk, with multi-gigabyte bundles and fragile packaging hooks.

Only pyannote required Python. Both whisper.cpp and llama.cpp use C++ and ggml with Rust
bindings (`whisper-rs` and `llama-cpp-2`). sherpa-onnx supports diarization without torch ([ADR-0004](./ADR-0004_話者分離はsherpa-onnxで実現.md)).

## Decision

Adopt **option B**, running all ML in process through Rust. Remove Python, FastAPI, the
sidecar, localhost HTTP, PyInstaller and torch. Connect the UI to the core via Tauri
`invoke` and `event`.

### Fallbacks

At the user's request, commit before measuring diarization error rate (DER).

- **C**. If Japanese diarization proves inadequate, swap the diarization trait implementation
  and lazily start a thin Python sidecar for full torch-based `pyannote.audio` in Phase 2.
  Keep Phase 1 Python-free and Whisper and llama native.
- **A**. Reject the all-Python sidecar because neither Whisper nor llama requires Python.

## Consequences

One Rust binary plus model files leaves model delivery and signing as the main packaging work.
Removing process supervision and localhost authentication reduces startup time, failure modes
and attack surface. The author must learn Rust across the backend. Experiments and model swaps
are harder than in Python, so pin stable defaults. Keep option C until Japanese quality is known.
