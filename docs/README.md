# Documentation

## Find a document

| Topic | Where to look |
|---|---|
| Goals, beta milestones and current progress | [Roadmap](product/roadmap.md) |
| Problems and scope | [Requirements](product/requirements.md) |
| Commands, events, data model and processing steps | [Specification](engineering/spec.md) |
| Components and data flow | [Architecture](engineering/architecture.md) |
| User guides | [Install on macOS](guides/install-macos.md) · [Set up MCP](guides/mcp.md) |
| Operations | [Release and update](operations/release-and-update.md) · [Usage numbers](operations/usage-numbers.md) |
| Changes by version | [Release notes](release-notes/) |
| Technical choices and alternatives | [Architecture decision records](decisions/) |
| Branches, commits, tags and pull requests | [Contributing](CONTRIBUTING.md) |
| Licensing and attribution | [License](../LICENSE) · [Notice](../NOTICE) · [CLA](../CLA.md) · [ADR-0027](decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) |

## Where to put new material

1. **Repository** — Keep code, settings and settled decisions here. Choose the folder
   above by audience and purpose. Keep engineering docs in sync with code. Put images
   in `images/`. Keep `CONTRIBUTING.md` here so GitHub can find it.
2. **Local storage and releases** — Keep large files out of Git. The app downloads
   transcription, summary, voice detection and speaker models to
   `~/Library/Application Support/com.daichi0812.mojiroku/models/`.
   Git ignores `*.gguf`, `*.bin`, `*.onnx` and generated binaries in `src-tauri/binaries/`.
   Builds produce the sidecars, app and disk image. Publish releases in `mojiroku-releases`.
3. **GitHub Issues and Projects** — Track tasks, bugs and feature requests in Issues.
   Use Projects for an overview. Discuss open designs in issues or PRs. Once settled,
   document the decision here and link back to it. Keep personal notes local.

Name decision records `decisions/ADR-NNNN_*.md` and add them to the decision index.
Keep evaluation tools such as [speaker comparisons](../eval/diarization/) in `eval/`.
Record results in the ADR and leave audio, models and generated files out of Git.

Write release notes in `release-notes/v<version>.md`. The script
`scripts/release-notes.sh` uses that file for the GitHub release description.
