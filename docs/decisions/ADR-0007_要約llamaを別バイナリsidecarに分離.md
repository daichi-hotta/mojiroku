# 0007. Isolate local llama.cpp summaries in a sidecar to avoid ggml collisions

- Status: Accepted, partially revises ADR-0003 on in-process coexistence
- Date: 2026-06-24

## Context

ADR-0003 assumed whisper.cpp and llama.cpp could share one Rust binary. Each vendors ggml,
exporting duplicate `ggml_*` symbols. The macOS linker accepts one copy. At runtime Whisper
then calls llama's ggml. Adding llama-cpp-2 to mojiroku-core made Whisper return **zero segments**
for the same recording. Removing it immediately restored transcription. The projects manually
synchronize ggml sources (llama.cpp#9267, ggml#1148, whisper.cpp#1887).

A quality check on a 15-minute Google Meet recording showed that local `Qwen2.5-7B-Instruct Q4_K_M`
on llama.cpp/Metal accurately extracted topics, decisions and actions with names and deadlines
from a Whisper transcript in about 40 seconds. Preserve that quality.

## Decision

- Keep Whisper in process in mojiroku-core and the app.
- Bundle `crates/mojiroku-llm` as a Tauri `externalBin`. Spawn it per summary, originally
  passing prompts over stdin and reading summaries from stdout. Each process links one ggml.
- Keep BYOK summaries (OpenAI and Anthropic via ureq) in mojiroku-core. They have no ggml dependency.
- Reject option B, pure Rust candle. Local llama passed the quality gate and support for
  quantized Qwen on Metal in candle was less mature.

## Consequences

The Rust sidecar preserves local inference at $0 and llama.cpp reference quality without
PyInstaller, torch or localhost. Loading a model per meeting is acceptable. Defer a resident
daemon until needed. Bundle and sign per OS using Tauri's target-triple naming.
Verify Phase 2 sherpa-onnx on hardware too, although ONNX Runtime should avoid ggml collisions.

## Implementation notes

- Calling `token_to_str` on each token breaks Japanese UTF-8 across boundaries. Accumulate
  `token_to_bytes` output and decode once at the end.
- Whisper hallucinates phrases such as “Thank you for watching” in silence. Add Silero VAD
  as a Phase 1a improvement (see the VAD section of the spec).
- **2026-10-22**. Pass a temporary file path in place of prompt text in arguments. Reuse
  live translation's `PromptFile` (exclusive creation, mode 0600, delete after use).
  Stop the summary or title sidecar after 60 minutes (`LOCAL_LLM_TIMEOUT`). This cap keeps
  a hung child from holding `HEAVY_ML_JOB` indefinitely and is independent of measured
  performance. Wait for the process to exit before returning the permit, even on timeout.
