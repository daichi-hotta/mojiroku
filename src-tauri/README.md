# mojiroku desktop shell

This Tauri v2 app manages windows, permissions, audio capture and packaging.
The frontend starts jobs through Tauri commands and receives progress events.
[mojiroku-core](../crates/mojiroku-core/) handles the ML pipeline.

[ADR-0003](../docs/decisions/ADR-0003_MLをRust単一ランタイムに集約.md) explains why the project
moved away from a Python service over localhost HTTP.
Local summaries use a separate Rust executable as described in
[ADR-0007](../docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md).

## Source layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs`, `src/lib.rs` | Start the app and register commands. |
| `src/commands/` | Handle requests for recording, imports, jobs, history, exports and settings. |
| `src/mic.rs`, `src/system_audio.rs` | Record microphone and macOS system audio with cpal and ScreenCaptureKit. |
| `src/audio/` | Stream audio to disk and mix tracks for playback. |
| `capabilities/` | Define Tauri permissions. |
| `icons/` | Store application icons. |

See the [repository README](../README.md) for build instructions.
