# 0021. Catch native exceptions at the FFI boundary and serialize heavy ML jobs

- Status: Accepted
- Date: 2026-07-03

See [ADR-0007](./ADR-0007_要約llamaを別バイナリsidecarに分離.md) for process isolation and [ADR-0009](./ADR-0009_話者分離スパイク結果.md) for sharing a process between Whisper and sherpa.

## Context

Overlapping meetings, file transcription and diarization on v0.3.0 caused crashes and
freezes on an M3 with 16 GB running macOS 26.5.1. Three reports including `docs/error.md`
and DiagnosticReports showed the same signature. Analysis of stripped binaries with
atos and disassembly revealed the runtime error.

```
Exception: EXC_CRASH (SIGABRT), abort() called
Triggered by Thread: tokio-rt-worker
fatal runtime error: Rust cannot catch foreign exceptions, aborting
```

Statically linked whisper.cpp, sherpa-onnx or ONNX Runtime threw a C++ exception,
likely `std::bad_alloc` or `Ort::Exception` under pressure. It unwound through FFI
into Rust's `spawn_blocking` and `catch_unwind`, which aborts on foreign exceptions.
The prebuilt sherpa-onnx C API lacks a catch and ONNX Runtime reports errors via
C++ exceptions.

Swap thrashing can also freeze the app. Whisper uses about 2 GB on Metal. Three
ONNX sessions, the 4.4 GB llama sidecar and several GB of temporary PCM when stopping
a meeting can exhaust 16 GB. A separate v0.2.0 `ggml_abort` in `ggml_metal_device_free`
during static destruction on exit did not recur in v0.3.0 or affect saved data. Defer it.

## Decision

### Catch native exceptions

Add `src/ffi_guard.cc` to `mojiroku-core` using build.rs and the cc crate.
Rust `guard()` calls C++ `mojiroku_cpp_guard`, which invokes an `extern "C-unwind"`
trampoline and the Whisper or sherpa closure inside try/catch.

Catch only `std::exception` derivatives in C++. Return `CoreError::Native` with
`what()` and a possible low-memory hint. Never use `catch (...)` because swallowing
Rust panics causes “Rust panics must be rethrown” and aborts. Let panics propagate.
Never call `catch_unwind` inside the trampoline. That recreates the original failure.

Guard `WhisperStt::load`, `WhisperStt::transcribe` including VAD and
`SherpaDiarizer::diarize` including consolidation embeddings. **Every new Whisper
or sherpa path must use the guard.** Direct `GGML_ABORT` calls still terminate
the process. A sidecar could isolate them, but all three observed failures involved
exceptions.

### Limit heavy jobs

Use `commands::HEAVY_ML_JOB`, a `tokio::sync::Semaphore(1)`, for app-wide exclusion
across STT, diarization and local summaries. Cover `transcribe_file`,
`stop_mic_recording`, `stop_meeting_recording` including mixing and local `summarize`.
Cloud BYOK stays outside. Save the WAV before waiting. Emit `stage="queued"` so
ProcessingOverlay and TemplateModal show the wait.

The original live preview yields by skipping ticks and discarding excess buffered
audio during heavy work. Avoid holding a permit throughout the meeting.

### Reduce peak memory

Drop `OfflineSpeakerDiarization` and its two ONNX sessions before consolidation in
`diarize()`, leaving one active session instead of three.

## Consequences

Users can retry after a native exception. Queuing trades concurrency for stability
on 16 GB machines. One C++ source and a build script have little build impact.
Three `ffi_guard` tests cover C++ errors, passing Rust panics through and normal
values. Real audio passed `transcribe_diarize_cli` with both guarded libraries.

## Update: live captions wait in line (2026-12-24, #472)

Live captions no longer skip a turn while other heavy work holds the permit. They wait for it and keep up
to 28 seconds of audio meanwhile
([ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)).
