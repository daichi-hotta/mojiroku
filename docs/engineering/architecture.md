# mojiroku architecture

[Requirements](../product/requirements.md) · [Technical specification](./spec.md) · [Decisions](../decisions/)

The initial design ran all ML inference inside a single Rust process to avoid packaging Python and PyTorch with PyInstaller ([ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md)). Local summaries were later moved into a separate sidecar binary because llama.cpp and whisper.cpp export conflicting ggml symbols ([ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)).

## Components

```text
React UI  ← Tauri commands and events →  Rust desktop shell
                                            │
                                         Rust core ── SQLite
                                            ├── whisper.cpp and sherpa-onnx
                                            ├── local summary sidecar (llama.cpp)
                                            └── optional OpenAI or Anthropic API
```

| Component | Responsibility |
|---|---|
| `frontend` | Render views, manage UI state, and invoke core commands through Tauri. |
| `src-tauri` | Manage windows, OS permissions, audio capture, packaging, and sidecar lifecycle. |
| `crates/mojiroku-core` | Manage models, run the transcription and diarization pipeline, and persist recordings in SQLite. Independent of Tauri and UI code so CLI tools and tests can reuse it directly. |
| `crates/mojiroku-llm` | Run local `llama.cpp` summaries and translations in a separate process. |
| `crates/mojiroku-stt` | Run optional Cohere Transcribe via `transcribe.cpp` in a separate process ([ADR-0066](../decisions/ADR-0066_Offer_Cohere_Transcribe_as_a_trial_choice_in_its_own_process.md)). |
| `crates/mojiroku-mcp` | Expose read-only meeting history to MCP clients over stdio (or relay). |

## From audio to minutes

1. Capture audio from a file, microphone, or live meeting (system audio plus optional mic).
2. Run Silero voice activity detection (VAD) to keep speech spans and drop silence.
3. Transcribe speech with `whisper-rs` (ggml/Metal), producing timestamped segments.
4. Detect speaker turns with `sherpa-onnx` and match them to transcript segments.
5. Generate minutes, summaries, or action items with `mojiroku-llm` (llama.cpp) or an optional cloud provider using the user's API key.
6. Save results in SQLite and emit progress updates to the UI through Tauri events.

Models are loaded and unloaded between stages to limit memory use on Macs with 8 GB of RAM.

## Key design decisions

| ADR | Topic |
|---|---|
| [ADR-0002](../decisions/ADR-0002_デスクトップ基盤にTauri-v2を採用.md) | Tauri v2 desktop shell |
| [ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md) | Rust native ML runtime and Python fallback boundary |
| [ADR-0004](../decisions/ADR-0004_話者分離はsherpa-onnxで実現.md) | Speaker diarization with sherpa-onnx and pyannote segmentation 3.0 ONNX weights |
| [ADR-0005](../decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md) | whisper.cpp with Metal acceleration |
| [ADR-0006](../decisions/ADR-0006_フロントはViteでNextは不採用.md) | Vite and React instead of Next.js |
| [ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md) | Separate llama.cpp sidecar to avoid ggml symbol collisions |

See [docs/decisions/README.md](../decisions/README.md) for the full list of decisions.
