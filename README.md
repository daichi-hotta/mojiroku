<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/icon/mojiroku-lockup-dark.svg">
    <img src="design/icon/mojiroku-lockup.svg" alt="mojiroku" height="56">
  </picture>
</h1>

**Record a meeting or import audio to get a speaker-labeled transcript, a summary and meeting minutes on your Mac.**

mojiroku supports Japanese and English. Transcription and summaries run locally by default.
Once you download the models, you can work offline without a subscription or API key.
For cloud summaries, you can supply your own OpenAI or Anthropic API key. Provider charges may apply.

The name comes from the Japanese 文字録, a written record. We use `mojiroku` throughout the app and codebase.
See [design/icon](./design/icon/) for the original artwork.

## Install on macOS

You need an Apple Silicon Mac (M1 or later) running macOS 11 or later.
[Download the latest disk image](https://mojiroku.com/download), open it and drag
`mojiroku.app` to Applications. Releases since v0.4.0 are signed with an Apple Developer ID
and notarized by Apple ([ADR-0022](./docs/decisions/ADR-0022_AppleDeveloperID署名とnotarization.md)).

See the [installation guide](./docs/guides/install-macos.md) or [website](https://mojiroku.com/en/).

## Live translation preview

While you record, open the **…** menu, choose **Show translation** and pick Japanese or English in
the right panel. Translation starts by itself once its model is ready.
The original transcript stays visible. You can stop translation while recording continues.
Translation requires at least 16 GB of RAM and downloads a separate 5.68 GB model on first use.
You can review saved captions alongside the recording. Check them for errors before relying on them.
See [ADR-0037](./docs/decisions/ADR-0037_Optional_local_live_translation.md) for measured limits.

## Build from source

On macOS, install Xcode, Rust 1.92 or later, CMake and Node.js 20 or later with npm.
Run these commands from the repository root.

```bash
npm install
npm --prefix frontend install
bash scripts/build-sidecar.sh
npm run dev
```

The script builds the LLM and MCP binaries that Tauri expects, including for a fresh workspace build.

```bash
npm run build                     # Bundle the app locally (unsigned by default)
npm --prefix frontend run build   # Build only the UI into frontend/dist
cargo build --workspace
cargo test --workspace
```

With [just](https://just.systems/) installed (`brew install just`), use `just dev` or
`just build` to build the sidecars automatically. Run `just test` for the Rust tests.

## Architecture

- [frontend](./frontend/) uses Vite, React, TypeScript and Tailwind v4 with React state ([ADR-0006](./docs/decisions/ADR-0006_フロントはViteでNextは不採用.md)).
  It communicates with [the Tauri v2 shell](./src-tauri/) through commands and events ([ADR-0002](./docs/decisions/ADR-0002_デスクトップ基盤にTauri-v2を採用.md)).
  The shell handles windows, permissions, audio capture and packaging.
- [mojiroku-core](./crates/mojiroku-core/) runs the audio pipeline independently of the UI.
  Rust bindings call whisper.cpp for transcription ([ADR-0005](./docs/decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md)) and sherpa-onnx for
  voiceprints and for meetings of more than eight people ([ADR-0004](./docs/decisions/ADR-0004_話者分離はsherpa-onnxで実現.md)).
- [mojiroku-llm](./crates/mojiroku-llm/) runs llama.cpp in a separate process to avoid
  conflicts with whisper.cpp. See the [original runtime design](./docs/decisions/ADR-0003_MLをRust単一ランタイムに集約.md) and [ADR-0007](./docs/decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md).
- [mojiroku-stt](./crates/mojiroku-stt/) runs two models in a separate process for the same reason:
  Nemotron for speaker diarization ([ADR-0070](./docs/decisions/ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md)) and, as an
  option, Cohere Transcribe ([ADR-0066](./docs/decisions/ADR-0066_Offer_Cohere_Transcribe_as_a_trial_choice_in_its_own_process.md)).
- [mojiroku-mcp](./crates/mojiroku-mcp/) gives MCP clients read-only access to meeting history.
- [landing](./landing/) contains the Astro website served as Cloudflare Workers static assets.

## Documentation

The app ships with microphone recording, searchable history, speaker identification and MCP support.
See the [roadmap](./docs/product/roadmap.md) for milestones and quality checks on real meetings.

- [Documentation index](./docs/README.md) and [release notes](./docs/release-notes/)
- [Search meeting notes from Claude](./docs/guides/mcp.md)
- [Product requirements](./docs/product/requirements.md) and [specification](./docs/engineering/spec.md)
- [Architecture](./docs/engineering/architecture.md) and [decision records](./docs/decisions/)
- [Contributing](./docs/CONTRIBUTING.md) and [agent instructions](./AGENTS.md)

## License

mojiroku is licensed under [AGPL-3.0-or-later](./LICENSE). Access to the source lets
users verify what stays on their device. See [ADR-0027](./docs/decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) for the rationale and
[NOTICE](./NOTICE) for third-party credits.

Contributors must agree to the [CLA](./CLA.md). The AGPL applies to distributed binaries
starting with v0.6.0. The former EULA prohibited redistribution of binaries through v0.5.1.
