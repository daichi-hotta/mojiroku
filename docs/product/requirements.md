# mojiroku product requirements

Initial draft from June 24, 2026. This document records the original product scope and constraints.
See the [roadmap](roadmap.md) for current release status and later scope changes.

[Specification](../engineering/spec.md) · [Architecture](../engineering/architecture.md) · [Decisions](../decisions/)

## 1. Purpose

Record a conversation or import an audio file and get a speaker-labeled transcript and meeting minutes on your Mac. Local models keep audio and text on the device by default and keep server inference costs at zero, so core features remain free even for heavy meeting schedules.

## 2. Target users

Individuals and small teams (project managers, researchers, freelancers, and students) who want to spend less time taking notes without paying monthly fees or uploading audio to third-party servers. Assume basic technical comfort, and require no separate runtime installation after installing the app.

## 3. Release plan

Ship the core recording-to-minutes workflow first, then add higher-risk capabilities incrementally.

| Phase | Goal | Approach |
|---|---|---|
| 1 | Turn a file into a transcript and minutes | Run inference in Rust without Python or PyTorch |
| 2 | Identify who spoke when | Start with `sherpa-onnx`; keep a Python diarization process as fallback |
| 3 | Record a microphone | Add recording controls and macOS permission handling |
| 4 | Capture system audio and package the app | Use platform APIs such as ScreenCaptureKit |

Include history, export, local summaries, and optional cloud summaries with a user API key in v1. Defer cloud sync, team sharing, live captions, and a web version.

## 4. Functional requirements

| ID | Feature | Expected behavior | Phase |
|---|---|---|---|
| FR-1 | Import | Open MP3, WAV, M4A, and similar audio formats, and the sound of MP4 and MOV videos | 1 |
| FR-2 | Transcribe | Run `whisper.cpp` via `whisper-rs` with large-v3 for Japanese using Core ML or Metal | 1 |
| FR-3 | Summarize | Generate minutes, summaries, and action items with a local GGUF model by default | 1 |
| FR-4 | Edit and export | Edit transcripts and minutes, copy to clipboard, or export Markdown, TXT, and DOCX | 1 |
| FR-5 | History | Save and reopen recordings locally | 1 |
| FR-6 | Settings | Choose summary model and language, and manage API keys. Defaults work without setup. | 1 |
| FR-7 | Speakers | Label segments with `sherpa-onnx` and let users rename speakers | 2 |
| FR-8 | Microphone | Record in-person meetings | 3 |
| FR-9 | Live input | Capture system audio from Zoom, Google Meet, and similar apps | 4 |
| FR-10 | Dictation | Hold a shortcut, speak, and paste cleaned text into any app ([ADR-0065](../decisions/ADR-0065_Dictate_into_other_apps_without_a_language_model.md)) | Later |

## 5. Quality and cost targets

| Area | Target |
|---|---|
| Speed | Transcribe several to over ten times faster than real time with large-v3 on Apple Silicon; verify on real Macs. |
| Privacy | Process locally by default. State clearly in Settings that supplying an OpenAI or Anthropic key sends text to that provider. |
| Memory | Support 8 GB Macs by unloading the transcription model before loading the summary model (spec §6). |
| Storage | Budget 1 to 3 GB for Whisper, several GB for GGUF, and several hundred MB for diarization. Measure total size and first-run download time (spec §10). |
| Platforms | Prioritize macOS, then Windows and Linux. |
| Cost | Zero server hosting cost and free local use. Users pay their provider only for optional API calls. |

## 6. Constraints

Plan first launch around multi-gigabyte model downloads. System audio capture requires OS permissions, including Screen Recording on macOS. Package `sherpa-onnx` and ONNX Runtime binaries per platform, and meet platform code-signing requirements (including notarization on macOS).

## 7. Risks and trade-offs

1. Smaller Whisper models struggle with Japanese, so large-v3 needs hardware acceleration. We chose `whisper.cpp` because `faster-whisper` uses CTranslate2, which lacks Metal support on Apple Silicon ([ADR-0005](../decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md)).
2. Running the ML pipeline in Rust avoids bundling Python, PyInstaller, and PyTorch, but model delivery and platform signing still need dedicated work ([ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md)).
3. Because this is the author's first Rust product, implementing the full backend in Rust carries extra ramp-up time.
4. Swapping ML models is slower to iterate on in Rust than in Python, so pin stable defaults and test alternatives offline first.
5. Japanese speaker diarization accuracy needs early evaluation on real meetings. If `sherpa-onnx` falls short, isolate diarization in a small Python process running `pyannote.audio` ([ADR-0004](../decisions/ADR-0004_話者分離はsherpa-onnxで実現.md)).
6. Free users rely on the default local model for Japanese minutes. Test small models on real hardware early and keep cloud API keys as a quality upgrade.
7. Live capture depends on OS APIs and permissions, and speaker labels can still contain errors.

## 8. Future options

Consider cloud sync, team sharing, additional languages, live captions, custom templates, and a web client. Once `ort` 2.0 stabilizes, a native Rust library such as `speakrs` could replace `sherpa-onnx`.

## 9. Glossary

| Term | Meaning |
|---|---|
| STT | Speech-to-text transcription |
| Diarization | Identifying who spoke when |
| `whisper.cpp` | C++ implementation of OpenAI Whisper on ggml, with Core ML and Metal support |
| `sherpa-onnx` | ONNX Runtime audio toolkit for speaker diarization without Python or PyTorch |
| `pyannote segmentation-3.0` | Speaker segmentation model (we use its ONNX weights only) |
| `llama.cpp` / GGUF | Local LLM runtime and quantized model weight format |
| BYOK | Bring your own key (user supplies a cloud provider API key) |
