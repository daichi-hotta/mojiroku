# mojiroku product requirements

Initial draft, June 24, 2026. This document describes the original proposal.
See the [roadmap](roadmap.md) for later changes to phases and scope.

[Specification](../engineering/spec.md) · [Architecture](../engineering/architecture.md) · [Decisions](../decisions/)

## 1. Purpose

A user records a conversation or opens an audio file and gets a transcript
with speaker labels and clear meeting minutes. Local models keep audio and text
on the device by default. They also eliminate server inference costs, so people
can use the core features for free even if they attend many meetings.

## 2. Who we are building for

Individuals and small teams, including project managers, researchers, freelancers
and students, want to spend less time taking notes. Many are uncomfortable with
monthly fees or sending audio to a third party. Assume basic technical skills.
The app should work after installation without a separate runtime.

## 3. Release plan

Deliver the core workflow first. Keep the full v1 scope and schedule the riskier parts later.

| Phase | Goal | Approach |
|---|---|---|
| 1 | Turn a file into a transcript and minutes | Avoid Python and PyTorch |
| 2 | Identify who spoke when | Start with sherpa-onnx and keep option C as a fallback |
| 3 | Record a microphone | Add recording controls and handle permissions |
| 4 | Capture system audio and package the app | Use platform APIs such as ScreenCaptureKit |

Include history, export, local summaries and optional cloud summaries with a user
API key in v1. Defer cloud sync, team sharing, live captions and a web version.

## 4. Functional requirements

| ID | Feature | Expected behavior | Phase |
|---|---|---|---|
| FR-1 | Import | Open MP3, WAV, M4A and similar formats | 1 |
| FR-2 | Transcribe | Use whisper.cpp via whisper-rs with large-v3 for Japanese and Core ML or Metal acceleration | 1 |
| FR-3 | Summarize | Offer minutes, summaries and action items using the bundled GGUF model by default | 1 |
| FR-4 | Edit and export | Edit transcripts and minutes, copy to the clipboard or export Markdown, TXT and DOCX | 1 |
| FR-5 | History | Save and reopen each recording locally | 1 |
| FR-6 | Settings | Let users choose a summary model and language and manage API keys. Defaults require no setup. | 1 |
| FR-7 | Speakers | Use sherpa-onnx to label each segment and let users rename speakers | 2 |
| FR-8 | Microphone | Record in person | 3 |
| FR-9 | Live input | Capture system audio from Zoom, Meet and similar apps | 4 |
| FR-10 | Dictation | Hold a shortcut, speak and paste the cleaned text into any app ([ADR-0065](../decisions/ADR-0065_Dictate_into_other_apps_with_the_models_of_the_minutes.md)) | Later |

## 5. Quality and cost targets

- **Speed** — Aim to transcribe several to over ten times faster than real time
  with large-v3 on Apple Silicon. Measure actual performance on a Mac.
- **Privacy** — Process locally by default. Explain in Settings that using an
  OpenAI or Anthropic key sends data to that provider.
- **Memory** — Support 8 GB Macs by unloading the speech model before loading
  the summary model (spec §6).
- **Storage** — Budget roughly 1–3 GB for Whisper, several GB for GGUF and
  several hundred MB for diarization. Avoiding PyTorch reduces the footprint.
  Measure total size and first-run download time (spec §10).
- **Platforms** — Prioritize macOS, then Windows and Linux.
- **Cost** — Target zero hosting costs and free local use. Users pay their
  provider for optional API calls.

## 6. Constraints

Plan the first launch around several GB of downloads. System audio requires
OS permissions, including screen recording on macOS. Package sherpa-onnx and
ONNX Runtime binaries for each platform. Meet platform signing requirements
and notarize macOS builds.

## 7. Risks and trade-offs

1. Smaller Whisper models struggle with Japanese. Large-v3 needs acceleration.
   We chose whisper.cpp because faster-whisper uses CTranslate2, which lacks
   Metal support and cannot use `device="mps"` on Apple Silicon ([ADR-0005](../decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md)).
2. Option B avoids packaging Python, PyInstaller and PyTorch by shipping a Rust
   binary and models. Model delivery and platform signing still need work ([ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md)).
3. This is the author's first Rust product. Moving the whole backend, including
   machine learning, to Rust adds learning time.
4. Swapping models is harder than in Python. Pin stable defaults and experiment offline.
5. Speaker detection uses acoustics, but Japanese accuracy still needs early
   testing. If it falls short, option C starts a small Python process for
   PyTorch and pyannote only when phase 2 needs it ([ADR-0004](../decisions/ADR-0004_話者分離はsherpa-onnxで実現.md)).
6. Free users depend on the default model's Japanese minutes. Test small models
   on real devices early and offer a cloud provider for higher quality.
7. Live capture depends on the operating system. Speaker labels can still be wrong.

## 8. Future options

Consider cloud sync, team sharing, more languages, live captions, custom templates
and a web app. Once ort 2.0 stabilizes, a Rust library such as speakrs could
replace sherpa-onnx.

## 9. Glossary

| Term | Meaning |
|---|---|
| STT | Speech to text, or transcription |
| Diarization | Identifying who spoke when |
| whisper.cpp | C++ implementation of OpenAI Whisper using ggml, with Core ML and Metal support |
| sherpa-onnx | ONNX Runtime audio toolkit that can separate speakers without Python or PyTorch |
| pyannote segmentation-3.0 | Speaker segmentation model. We use only its ONNX weights. |
| llama.cpp / GGUF | Local language model runtime and a file format for model weights, including quantized weights |
| BYOK | Bring your own key. The user supplies a cloud provider's API key. |
| Options B and C | B runs the pipeline in Rust. C moves only speaker detection to a Python process. |
