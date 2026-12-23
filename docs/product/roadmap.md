# mojiroku roadmap

[Requirements](requirements.md) · [Specification](../engineering/spec.md) · [Architecture](../engineering/architecture.md) · [Decisions](../decisions/)

## Goal

Give people a free, local alternative to Notion AI Meeting Notes. Record a meeting,
transcribe it and turn it into minutes. Search those notes from Claude or another
MCP client. Distribute the app through mojiroku.com and improve it with feedback
from people using it in real meetings.

Our main advantage over Granola, Fireflies, Otter and tl;dv is that the core
workflow runs offline once the models are installed. Local inference, static
hosting and local MCP keep the server budget at $0. We joined the Apple Developer
Program in July 2026 ($99 per year) for signing and notarization. The updater
verifies minisign signatures independently ([ADR-0020](../decisions/ADR-0020_自動リリースパイプライン.md)).

## Original beta scope

- **Beta 1** — Record a microphone or import audio, transcribe, create minutes,
  summaries or action items, and search local history.
- **Beta 2** — Add speaker labels with sherpa-onnx and access from MCP clients.
- **Later** — Windows and cloud sync. We moved two other items forward.
  The redesign brought Zoom and Meet audio capture into scope, and Apple signing
  and notarization shipped in July 2026 (ADR-0022).

## Studio redesign, June 2026

The original Claude Design project, “Mojiroku UIデザイン検討”, contains
`Mojiroku 案B Studio.dc.html` (17 screens) and `Mojiroku Prototype.dc.html`
(interactions). The design used a dark theme, indigo, Noto Sans JP and DM Mono.

Wire each screen to Tauri commands and events. Keep prototype data out of builds.
Sending to AI services, integrations and calendars requires a user action.
Avoid automatic sync. Use local fonts for offline access, with Hiragino Sans on
macOS and bundled DM Mono from `@fontsource` for numbers and timestamps.
The initial design only covered dark mode. See ADR-0045 for later theme support.

### Screen plan

| Screens | Purpose | Plan |
|---|---|---|
| 01 | First download | Show progress in `ProcessingOverlay`. Use beta feedback to decide whether to add onboarding. |
| 02–05, 07 | Import, record, review, browse history and change settings | Phase 5 connects progress events for decoding, transcription, speaker detection and merging. |
| 06, 10 | Choose a template, format Markdown, open ChatGPT or Claude, or copy for MCP | Phase 5, frontend |
| 08 | Capture system audio and take live notes, as in Granola and Fireflies | Phase 7, test macOS APIs and permissions first |
| 09 | Recognize returning speakers on the device, as in Otter | Phase 8, suggest TitaNet matches and tune the threshold |
| 11 | Ask about a meeting and see the supporting quotes, as in Otter Chat or AskFred | Start with the whole transcript (#37). Add retrieval if real meetings require it. |
| 12 | Google Calendar, Notion, Slack and Obsidian, comparable to Fireflies and tl;dv | Phase 6, user-initiated transfers |
| 13 | Record from the menu bar or with ⌥⌘R | Phase 11, Tauri tray and global shortcut |
| 14 | Language detection, Japanese translation and SRT subtitles | Phase 10, #40 |
| 15 | Navigate long meetings by discussion topic | Phase 10, #39 |
| 16 | Collect decisions and open tasks across a series | Phase 9, #38 |
| 17 | Explain offline use and compare cloud tools | Website and onboarding |

### Preview screens, December 23, 2026

Meeting mode, speaker library, chapters, translation, questions and series
digests now use real data. We removed the mocks (#21).

There will be no separate integration with Zoom, Google Meet or Teams (#41).
System audio capture already records any of them without a bot, and the calendar
import covers scheduled meetings. Prompting for calls that are not on the
calendar stays in #3.

The manual step for hiding previews was missed through v0.5.2. Since v0.5.3
previews have been limited to the development server. Automate this restriction
for any future mock screens.

## Progress by phase

| Phase | Delivered | Reference |
|---|---|---|
| Scaffold | Tauri v2, Vite, React and Rust workspace | `9b03758` |
| 1a | Japanese file transcription with whisper.cpp and Metal | `ccd20b9` |
| 1b | Local llama.cpp summaries and optional cloud keys | `f8f2127`, [ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md) |
| VAD | Silero prevents invented speech during silence | `a53521f`, [ADR-0008](../decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md) |
| 1c | Microphone, history and SQLite FTS5 search | Beta 1 |
| 2 | Speaker diarization using sherpa-onnx and pyannote segmentation 3.0 ONNX | `924ad81`, ADR-0009 |
| 3 | MCP server using the phase 1c database | `c9b31a7`, ADR-0010, beta 2 |
| 4 | Website and disk image downloads | ADR-0011, [ADR-0022](../decisions/ADR-0022_AppleDeveloperID署名とnotarization.md) |

### Phase 5 — Redesign and updates

Studio introduced sharing, copy tools, progress indicators and previews.
The Tauri updater passed a real 0.2.0 to 0.3.0 update on June 30, 2026.
On July 3, v0.4.0 proved automatic publication with Apple signing and notarization.
A version bump on main triggers an Ubuntu check, a macos-26 build and signature
checks, publication to mojiroku-releases and delivery through the Worker ([ADR-0020](../decisions/ADR-0020_自動リリースパイプライン.md)).

### English and Japanese support

Increased traffic from the US and Canada prompted us to ship the bilingual site
and app ahead of phase 10. The changes merged into develop on July 4, 2026.

- Astro serves English at `/en/` with hreflang and `og.en.png`. Japanese stays at `/` to preserve existing links.
- Japanese defines the dictionary shape in `frontend/src/i18n`. TypeScript checks English.
- `settings.language` controls summaries, speaker labels and export headings.
  Qwen2.5-7B passed the English summary test using the sidecar's `--lang` option.
- We mapped 29 common errors to `error.*` keys. Unknown errors retain the original text.

> **Issue #66 correction (2026-09-04):** Transcription now defaults to Whisper language
> auto-detection independently of the app/content language. Japanese or English can still be
> forced explicitly. Legacy empty `transcribe_language` values are interpreted as auto-detection.
>
> **Superseded by ADR-0051 (2026-12-19, Issue #195):** Settings offers only Japanese or
> English. An unset value follows the app language and is written as it on load; Auto and
> mixed run only for jobs queued by an older version.

### Phase 6 — Integrations and export (complete)

- Save preferences in `settings.json` and API keys in Keychain. Route summaries locally or to the selected provider (ADR-0012).
- Export local files and Obsidian notes with front matter, Markdown, text and SRT.
- Send to a Notion parent page using an internal token (ADR-0013). Send summaries as Slack mrkdwn through an incoming webhook (ADR-0014). Both passed live tests.
- Print content to PDF with `window.print`, `core:webview:allow-print` and `@media print`. System fonts support selectable CJK text. We checked a PDF visually (ADR-0015).
- Read a private iCal feed without OAuth. Expand DAILY and WEEKLY rules in local wall time and prepare recordings using event titles. Fixtures passed. Check a live feed before distribution ([ADR-0016](../decisions/ADR-0016_カレンダー取り込み.md)).
- Connect Slack, Notion and Google through OAuth ([ADR-0019](../decisions/ADR-0019_連携のOAuthワンクリック化.md)). All three passed on a Mac. They share a loopback callback and PKCE. A Worker brokers Slack and Notion. Google uses desktop PKCE directly with the Calendar API and keeps iCal as a fallback.

#### Google review as of August 30, 2026 (#42)

Brand review passed on August 30. The consent screen shows the app name, logo
and website. Sensitive scope review is still pending submission. ADR-0016
originally ruled out desktop OAuth partly for this reason. ADR-0019 accepted
the unverified-app warning and 100-user limit during beta.

The project had used 1 of 100 lifetime authorizations. This limit never resets.
To remove it and the warning, submit an unlisted English YouTube demo showing
consent and use of event titles. The English UI shipped in v0.5.0. Explain that
the app only requests `calendar.events.readonly` and handles events locally.

### Phase 7 — Meeting mode

The June 27, 2026 experiment in `spikes/meeting-audio/` verified continuous
48 kHz system audio on macOS 26.5 using ScreenCaptureKit v8 from Rust ([ADR-0017](../decisions/ADR-0017_会議モードのシステム音声キャプチャ.md)).
We did not need a Core Audio tap. Rebuilding an ad hoc app changed its code
hash. The resulting `get()` error was detectable, but users had to remove
and re-add the app in System Settings. Developer ID signing should keep permissions stable.

That experiment covered one source. Check real calls, Swift runtime packaging
and drift between the microphone and system clocks with host timestamps over
a 60-minute recording. The original plan brought meeting mode forward because
of beta demand. Use feedback and feasibility tests to prioritize phases 6–11.

### Phase 8 — Speaker library (shipped)

The June 28 experiment compared two real recordings using the existing TitaNet
model. Cosine similarity peaked at 0.926 for the same person and at most 0.61
for others ([ADR-0018](../decisions/ADR-0018_話者ライブラリの声紋照合.md)). With only one independent positive pair on the same device,
we still need to tune the threshold and minimum enrollment duration in practice.

`DiarizationResult` exposes existing voice embeddings. Store v4 saves embeddings,
library entries and matches through three recording paths. It compares each
voice to the library while excluding the current recording. The first UI let
people manage speakers and review suggestions. The original evaluation did
not cover the full click path on a Mac.

#### Corrections (#19)

Since v0.5.2, selecting a speaker on a line updates `segments.speaker_id`.
Choosing the same speaker keeps the summary current. Corrections survive
another diarization pass ([ADR-0060](../decisions/ADR-0060_Keep_hand-corrected_speakers_when_speakers_are_detected_again.md), [spec §9.1](../engineering/spec.md)).
`eval/diarization/from_corrections.py` estimates the fraction of incorrect
assignments (#340). Tuning from corrections and the third increment remain open.

### Phases 9–11

- **9, questions and digests** — Mark tasks done (#336, #337) and see open
  tasks on Home (#342, #343). A local model reads one full transcript to
  answer questions ([ADR-0064](../decisions/ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md), #37). A recording opens a digest of saved decisions
  and tasks across its series (#38). Verify it on a real series. Questions
  across recordings need an experiment and an ADR first.
- **10, languages and chapters** — Saved transcript translation ([ADR-0062](../decisions/ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md), #40)
  and topic navigation ([ADR-0063](../decisions/ADR-0063_Take_the_chapters_of_a_recording_from_its_minutes.md), #39) are implemented. Check both on real meetings.
- **11, quick recording** — Check macOS permissions for the menu bar and
  global shortcut. Continue gathering feedback before expanding to Windows.

## Required checks

- **Quality** — Test summaries on real Japanese meetings with several speakers.
  Qwen2.5-7B Q4_K_M passed. After retesting on August 30, 2026, we chose
  Qwen3.5-9B for Macs with at least 16 GB (ADR-0030). On September 23 we moved
  smaller Macs to Qwen3.5-4B after blocking simplified Chinese output (ADR-0043/0044).
- **Distribution** — On June 27, a quarantined unsigned download on macOS 26
  showed a damaged-app warning until we removed the quarantine attribute.
  Since July, verify each signed release on a clean Mac by double-clicking
  a quarantined download. It must open without a warning.
- **Feasibility** — Verify hardware support before promising dates. The
  faster-whisper Metal assumption proved wrong. Test first, record the decision,
  then implement. The phase 7 and 8 tests above have limits. For local
  retrieval-augmented generation (RAG), test embeddings, search and citation
  accuracy while keeping the language model separate from Whisper.

## Key decisions

- We built MCP access as soon as the history database was ready.
- We chose Vite for the frontend ([ADR-0006](../decisions/ADR-0006_フロントはViteでNextは不採用.md)).
- The original design ran all inference in one Rust process ([ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md)).
  We moved llama.cpp to a separate process because its ggml symbols conflict
  with whisper.cpp ([ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)).
- We run `WhisperVadContext` separately because `state.full()` skips built-in voice detection.
- GitHub Actions publishes releases and the website Worker serves update manifests (ADR-0020).

The original list of follow-up decisions included local RAG, authentication
and the limits on sending data to integrations.
