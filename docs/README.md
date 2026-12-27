# Documentation

## Find a document

| Topic | Where to look |
|---|---|
| Goals, milestones, and current progress | [Roadmap](product/roadmap.md) |
| Problems and scope | [Requirements](product/requirements.md) |
| Commands, events, data model, and processing steps | [Specification](engineering/spec.md) |
| Components and data flow | [Architecture](engineering/architecture.md) |
| User guides | [Install on macOS](guides/install-macos.md) · [Set up MCP](guides/mcp.md) |
| Operations | [Release and update](operations/release-and-update.md) · [Usage numbers](operations/usage-numbers.md) |
| Changes by version | [Release notes](release-notes/) |
| Technical choices and alternatives | [Architecture decision records](decisions/) |
| Branches, commits, tags, and pull requests | [Contributing](CONTRIBUTING.md) |
| Licensing and attribution | [License](../LICENSE) · [Notice](../NOTICE) · [CLA](../CLA.md) · [ADR-0027](decisions/ADR-0027_ライセンスをAGPL-3.0とCLAに決定.md) |

## Where to put new material

| Location | What belongs there |
|---|---|
| Repository | Keep code, settings, and settled decisions in the repository. Under `docs/`, pick a subfolder by audience and purpose, keep engineering docs in sync with code, put images in `docs/images/`, and keep `CONTRIBUTING.md` in `docs/` so GitHub discovers it. |
| Local storage and releases | Large binaries and model weights stay out of Git. The app downloads models to `~/Library/Application Support/com.daichihotta.mojiroku/models/`. Git ignores `*.gguf`, `*.bin`, `*.onnx`, and generated binaries in `src-tauri/binaries/`. Publish builds in `mojiroku-releases`. The films of the home page (`landing/src/films/`, under 2 MB each) are in Git, because the site is built from them ([ADR-0074](decisions/ADR-0074_Keep_the_home_page_films_in_Git_and_serve_them_through_the_Worker.md)). |
| GitHub Issues and Projects | Tasks, bugs, feature requests, and open design discussions. Once a design is settled, record the decision in `docs/` and link back to it from the issue. Keep personal notes local. |

Name decision records `decisions/ADR-NNNN_<title>.md` and add each one to the [decision index](decisions/README.md).
Keep evaluation tools such as [speaker comparisons](../eval/diarization/) in `eval/`. Record evaluation results in the relevant ADR, and keep audio, models, and raw outputs out of Git.

Write release notes in `release-notes/v<version>.md` (English) and `release-notes/ja/v<version>.md` (Japanese, with the release date). The GitHub release and the changelog on the website use them, see [Publish a release](operations/release-and-update.md#2-publish-a-release).
