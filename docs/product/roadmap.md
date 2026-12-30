# mojiroku roadmap

[Requirements](requirements.md) · [Specification](../engineering/spec.md) · [Architecture](../engineering/architecture.md) · [Decisions](../decisions/)

## Goal

Provide a free, local desktop alternative to Notion AI Meeting Notes. Record or import a meeting, transcribe it, generate structured minutes, and search your notes locally or from Claude via MCP. Distribute signed macOS builds through `mojiroku.com` and iterate from real meeting feedback.

Core features work offline once models are downloaded. Local inference, static hosting, and local MCP keep server infrastructure at $0; the only recurring cost is the Apple Developer Program ($99/year, joined July 2026 for signing and notarization). The in-app updater verifies minisign signatures independently ([ADR-0020](../decisions/ADR-0020_自動リリースパイプライン.md)).

## Current status

Most of the original beta and Studio redesign scope has shipped or merged to `develop`. Preview mock screens were removed on December 23, 2026 (#21).

| Area | Status | Details |
|---|---|---|
| Core transcription and summaries | Shipped | `whisper.cpp` (Metal) with Silero VAD ([ADR-0008](../decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md), [ADR-0031](../decisions/ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md)), `llama.cpp` sidecar ([ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)), optional BYOK cloud summaries (ADR-0012), SQLite FTS5 history. |
| Distribution and updates | Shipped | Signed, notarized `.dmg` at `mojiroku.com` ([ADR-0022](../decisions/ADR-0022_AppleDeveloperID署名とnotarization.md)), automated GitHub Actions release pipeline and Tauri updater ([ADR-0020](../decisions/ADR-0020_自動リリースパイプライン.md)), R2 release delivery (ADR-0055). |
| Bilingual UI and content (ja/en) | Shipped | English website at `/en/`, typed app dictionary (`frontend/src/i18n`), Japanese/English transcription setting ([ADR-0051](../decisions/ADR-0051_Offer_only_Japanese_or_English_as_the_transcription_language.md)). |
| Integrations and exports | Shipped | Local Markdown/TXT/SRT/Obsidian exports, PDF printing ([ADR-0015](../decisions/ADR-0015_PDF書き出し.md)), Notion/Slack/Google Calendar one-click OAuth ([ADR-0019](../decisions/ADR-0019_連携のOAuthワンクリック化.md)), private iCal fallback ([ADR-0016](../decisions/ADR-0016_カレンダー取り込み.md); fixture tests passed, live feed check still open before distribution). All external transfers require explicit user action. |
| Local MCP server | Shipped | Read-only stdio server bundled inside `mojiroku.app` ([ADR-0010](../decisions/ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md)), one-click Claude setup ([ADR-0053](../decisions/ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md)). |
| Meeting mode (system audio) | Shipped | In-process ScreenCaptureKit capture ([ADR-0017](../decisions/ADR-0017_会議モードのシステム音声キャプチャ.md)), leaked remote-audio filtering ([ADR-0050](../decisions/ADR-0050_Drop_meeting_mic_segments_that_are_leaked_remote_audio.md)), system-audio-only lecture mode (#193). Remaining checks: real-call compatibility, Swift runtime packaging, and 60-minute mic/system clock drift. |
| Speaker library and corrections | Shipped | Local TitaNet voiceprint matching ([ADR-0018](../decisions/ADR-0018_話者ライブラリの声紋照合.md)), automatic speaker naming (ADR-0058), per-line speaker edits preserved across re-diarization ([ADR-0060](../decisions/ADR-0060_Keep_hand-corrected_speakers_when_speakers_are_detected_again.md)), correction history (#332), and correction-based error-rate estimate (#340). Still open: threshold and minimum enrollment tuning, full Mac UI click-path check, and correction-based tuning / increment 3 (#19). |
| Meeting Q&A, digests, chapters, translation, language switching | Shipped | Full-transcript Q&A ([ADR-0064](../decisions/ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md)), recurring-series digest (#38), minutes-based chapters ([ADR-0063](../decisions/ADR-0063_Take_the_chapters_of_a_recording_from_its_minutes.md)), background transcript translation ([ADR-0062](../decisions/ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md)), mid-meeting language switching ([ADR-0061](../decisions/ADR-0061_Transcribe_each_part_of_a_meeting_in_the_language_chosen_at_that_time.md)). Real-meeting verification is still open. |
| System-wide voice dictation | Shipped | Hold or double-tap a key to type into any app, with no language model ([ADR-0065](../decisions/ADR-0065_Dictate_into_other_apps_without_a_language_model.md)), and a history on this Mac ([ADR-0072](../decisions/ADR-0072_Keep_a_history_of_dictations_in_a_database_of_its_own.md)). |
| Optional accounts and claude.ai relay | Planned | Account design recorded ([ADR-0054](../decisions/ADR-0054_Optional_mojiroku_accounts_with_Apple_and_Google_sign-in.md), #266); relay prototyped for one Mac (#265). |
| Questions about several meetings | On `develop` | The model on this Mac answers from the minutes of the recordings chosen in the history ([ADR-0096](../decisions/ADR-0096_Answer_questions_about_several_meetings_from_their_minutes.md)). |
| Forgotten recordings | On `develop` | A notification asks once when nobody has talked for 15 minutes during a recording. |
| Videos | On `develop` | MP4 and MOV files can be imported. Only their sound is kept ([ADR-0097](../decisions/ADR-0097_Keep_only_the_sound_of_an_imported_video.md)). |
| Recording from the menu bar | On `develop` | The icon starts a meeting recording, and stops and saves a running one (#630). |
| Global shortcut for recording | On `develop` | Keys chosen in Settings start and stop a recording from any app. They need no permission. |
| Minutes in a folder | On `develop` | New minutes are saved as Markdown in a folder that the user chooses, and earlier ones on request ([ADR-0092](../decisions/ADR-0092_Keep_minutes_in_a_folder_of_the_user.md)). If a service syncs that folder, it sends them on. |
| To-dos of one person | On `develop` | Home shows the open to-dos of a chosen person, and copies them as a Markdown checklist. |
| Tags | On `develop` | Recordings carry tags, and the history shows only those with a chosen one. |
| Recordings of a person | On `develop` | The speaker library opens the history with only the recordings of a person. |
| Filter by month | On `develop` | The history shows only the recordings of a chosen month. |
| Speaking time | On `develop` | The transcript shows how much each person spoke. |
| Playback memory | On `develop` | Playback keeps its speed, and goes on where it stopped in a recording. |
| Skip silence | On `develop` | Playback can jump over parts of three seconds or more without a transcript line. |
| Spoken line breaks | On `develop` | Dictation can start a new line where the user says 「改行」 or "new line" ([ADR-0065](../decisions/ADR-0065_Dictate_into_other_apps_without_a_language_model.md)). |
| Paragraphs in dictation | On `develop` | A long dictation can start a paragraph where the user pauses between two sentences ([ADR-0065](../decisions/ADR-0065_Dictate_into_other_apps_without_a_language_model.md)). |
| Backup | On `develop` | Settings copies the history, the terms and the summary templates to a folder, with or without the audio, and brings back what the app does not have ([ADR-0094](../decisions/ADR-0094_Copy_the_history_to_a_folder_and_bring_back_only_what_is_missing.md)). |
| Remove a passage | On `develop` | Chosen lines go from a transcript, and their audio becomes silent ([ADR-0095](../decisions/ADR-0095_Remove_a_passage_by_silencing_it.md)). |
| Windows support | On `develop` | Recording, transcription, minutes and dictation work ([ADR-0084](../decisions/ADR-0084_Build_mojiroku_for_Windows_without_dictation_first.md), [ADR-0093](../decisions/ADR-0093_Dictate_into_other_apps_on_Windows.md)). It goes out through the Microsoft Store ([ADR-0087](../decisions/ADR-0087_Offer_mojiroku_for_Windows_in_the_Microsoft_Store.md), #194). |

Separate platform integrations for Zoom, Google Meet, and Teams were dropped (#41). System audio capture records any meeting app without a bot, and calendar import covers scheduled calls. For a call outside the calendar, mojiroku can ask when the Zoom or Teams app opens the microphone (#3, [ADR-0081](../decisions/ADR-0081_Ask_about_a_call_when_Zoom_or_Teams_opens_the_microphone.md)). It does not notice calls in a browser, such as Google Meet.

## Open gates and operational blockers

### Google OAuth sensitive-scope review (#42)

Brand review passed on August 30, 2026, so the consent screen displays the app name, logo, and website. Sensitive-scope review for `calendar.events.readonly` has not been submitted yet. Until it passes, Google shows an unverified-app warning and caps the project at 100 lifetime authorizations (non-resettable; 1 of 100 used as of August 30, 2026). Submitting it requires an unlisted English YouTube demo showing the consent flow and how event titles are used locally.

### Quality and distribution checks

| Gate | Requirement | Current standard |
|---|---|---|
| Summary quality | Evaluate local models on real multi-speaker Japanese meetings before changing defaults. | Qwen3.5-9B Q4_K_M on Macs with 16 GB+ RAM (ADR-0030) and Qwen3.5-4B Q4_K_M on smaller Macs with simplified-Chinese token blocking (ADR-0043, ADR-0044). |
| Distribution | Double-clicking a quarantined `.dmg` on a clean Mac opens without warnings. | Signed releases since v0.4.0 ([ADR-0022](../decisions/ADR-0022_AppleDeveloperID署名とnotarization.md)); verify each signed release on a clean Mac alongside `signed.yml`. |
| Feasibility spikes | Verify hardware and OS behavior before committing to dates (learned from `faster-whisper` lacking Metal). | Required before a search over all meetings without choosing them (local RAG). |

## Design principles

- **Offline first, explicit outbound transfers.** External integrations (cloud LLM, Notion, Slack, Google Calendar) transmit data only on explicit user action, never via background sync. A folder for minutes that the user chose can be synced by its own service. Local fonts (macOS Hiragino Sans and bundled `@fontsource` DM Mono) avoid CDN dependencies.
- **Keep preview mocks out of releases.** Unfinished UI was accidentally shipped until v0.5.2; since v0.5.3, previews have been limited to the development server. Automate this guard for any future mock screens.
- **One place for detailed decisions.** This roadmap stays at milestone level. Detailed requirements live in [requirements.md](requirements.md), contracts in [spec.md](../engineering/spec.md), and technical rationale in [docs/decisions/](../decisions/).

## Milestone history

| Phase | Milestone | Reference |
|---|---|---|
| Scaffold | Tauri v2, Vite, React, and Rust workspace | `9b03758` |
| Phase 1a to 1c (Beta 1) | File and mic transcription (`whisper.cpp`), Silero VAD, `llama.cpp` sidecar summaries, SQLite FTS5 history | `ccd20b9`, `f8f2127`, `a53521f`, [ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md), [ADR-0008](../decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md) |
| Phase 2 and 3 (Beta 2) | Speaker diarization (`sherpa-onnx` + pyannote seg-3.0) and read-only local MCP server | `924ad81`, `c9b31a7`, [ADR-0009](../decisions/ADR-0009_話者分離スパイク結果.md), [ADR-0010](../decisions/ADR-0010_ローカルMCPサーバーをstdio別バイナリで提供.md) |
| Phase 4 | `mojiroku.com` landing page and disk image downloads (unsigned until v0.4.0) | [ADR-0011](../decisions/ADR-0011_配布は未署名dmgでCloudflareとReleases.md), [ADR-0022](../decisions/ADR-0022_AppleDeveloperID署名とnotarization.md) |
| Phase 5 | Studio UI redesign, in-app Tauri updater (v0.3.0, June 2026), and first signed automated release (v0.4.0, July 2026) | [ADR-0020](../decisions/ADR-0020_自動リリースパイプライン.md), [ADR-0022](../decisions/ADR-0022_AppleDeveloperID署名とnotarization.md) |
| i18n | Bilingual website (`/en/`) and app UI (July 2026) | `frontend/src/i18n`, `landing/src/pages/en` |
| Phase 6 | Exports (Markdown, Obsidian, PDF) and OAuth integrations (Slack, Notion, Google Calendar) | [ADR-0012](../decisions/ADR-0012_設定永続化とBYOKキーチェーンと要約分岐.md) to [ADR-0016](../decisions/ADR-0016_カレンダー取り込み.md), [ADR-0019](../decisions/ADR-0019_連携のOAuthワンクリック化.md) |
| Phase 7 and 8 | Meeting mode (ScreenCaptureKit), speaker library, and per-line speaker corrections | [ADR-0017](../decisions/ADR-0017_会議モードのシステム音声キャプチャ.md), [ADR-0018](../decisions/ADR-0018_話者ライブラリの声紋照合.md), [ADR-0060](../decisions/ADR-0060_Keep_hand-corrected_speakers_when_speakers_are_detected_again.md) |
| Phase 9 and 10 | Open task tracking, meeting Q&A, series digests, chapters, and background transcript translation | [ADR-0062](../decisions/ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md) to [ADR-0064](../decisions/ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md) |
