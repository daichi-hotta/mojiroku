# mojiroku architecture

[Requirements](../product/requirements.md) · [Technical specification](./spec.md) · [Decisions](../decisions/)

The original design (option B) ran all inference in a single Rust process.
This avoided packaging Python and PyTorch with PyInstaller. We later moved
llama.cpp into a separate executable to prevent conflicts with whisper.cpp
([ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)).

## Components

```text
React UI  ← Tauri commands and events →  Rust desktop shell
                                            │
                                         Rust core ── SQLite
                                            ├── whisper.cpp and sherpa-onnx
                                            ├── local summary process (llama.cpp)
                                            └── optional OpenAI or Anthropic API
```

| Component | Responsibility |
|---|---|
| `frontend` | Render views and handle input and state. Ask the core to process files. |
| `src-tauri` | Manage windows, permissions, audio capture, packaging and communication with the core. |
| `crates/mojiroku-core` | Manage models, run the pipeline and save results. Keeping UI and Tauri dependencies out lets us test it separately and reuse it in command-line tools. |
| `crates/mojiroku-llm` | Run local summaries in a separate process. |

## From audio to minutes

1. Read audio from a file, microphone or live meeting.
2. Use Silero voice activity detection (VAD) to identify speech and skip silence.
3. Transcribe with whisper-rs (ggml/Metal). Each segment has a start, end and text.
4. Use sherpa-onnx to find speaker turns (phase 2). Match turns to segments and add speaker IDs.
5. Generate a summary and action items with llama-cpp-2 or a provider the user selects with their own API key.
6. Save results in SQLite. Send progress and results to the UI through Tauri events.

Load and unload models between stages to limit memory use on Macs with 8 GB of RAM.

## Design decisions

- [0002 — Tauri v2 desktop shell](../decisions/ADR-0002_デスクトップ基盤にTauri-v2を採用.md)
- [0003 — Original Rust runtime and fallback plan](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md)
- [0004 — Speaker diarization with sherpa-onnx and pyannote segmentation 3.0 ONNX weights](../decisions/ADR-0004_話者分離はsherpa-onnxで実現.md)
- [0005 — whisper.cpp, Metal support and trade-offs](../decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md)
- [0006 — Vite and the reasons for ruling out Next.js](../decisions/ADR-0006_フロントはViteでNextは不採用.md)

## Questions raised during the original design

- Which GGUF model produces usable Japanese minutes on a Mac (spec §8)?
- Which clustering threshold works when the speaker count is unknown (§9)?
- How do bundled models and first-run downloads affect size and setup (§§10, 14)?
- Does the Japanese diarization error rate justify option B or the fallback in option C (ADR-0004)?
