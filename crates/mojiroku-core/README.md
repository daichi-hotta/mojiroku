# mojiroku-core

This Rust library handles speech recognition, speaker identification, storage and summary preparation.
It has no UI or Tauri dependency. Tests, command-line tools and the desktop app use the same pipeline.

## Source layout

| Path under `src/` | Responsibility |
| --- | --- |
| `stt/` | Run Whisper through whisper-rs and use Silero to skip silence. |
| `diarization/` | Tell speakers apart with Nemotron in `mojiroku-stt`, or with pyannote segmentation and clustering in sherpa-onnx, which also makes the speaker embeddings. |
| `vad/` | Define speech intervals and the voice activity detector interface. |
| `summarize/` | Build prompts and support OpenAI and Anthropic with the user's own key. |
| `models/` | Select, download, verify and cache models. |
| `store/` | Save and search recordings in SQLite with rusqlite. |
| `schemas.rs` | Define recordings, transcripts, segments, speakers, summaries, action items and templates. |

## Design notes

- The number of speakers is unknown. Test clustering thresholds on real Japanese meetings.
  See [the specification, section 9](../../docs/engineering/spec.md) and
  [ADR-0004](../../docs/decisions/ADR-0004_話者分離はsherpa-onnxで実現.md).
  The original fallback plan was to run pyannote through Python if sherpa-onnx proved insufficient.
- Test the default GGUF model on real hardware with Japanese meeting minutes.
  [mojiroku-llm](../mojiroku-llm/) runs local summaries in a separate process.
  Linking llama.cpp and Whisper together breaks transcription because they share ggml symbols.
  See [ADR-0007](../../docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md).
