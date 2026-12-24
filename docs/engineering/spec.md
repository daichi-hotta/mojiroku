# mojiroku technical specification

Initial draft, June 24, 2026, with later implementation notes.
[Requirements](../product/requirements.md) · [Architecture](architecture.md) · [Decisions](../decisions/)

## 1. System overview

The initial proposal (option B) ran all models in one Rust process.
Later, ADR-0007 moved local summaries into a separate process. The original
stack and example interfaces below describe the proposal. See the architecture
and decision records for changes.

```text
Vite + React  ← Tauri invoke / event →  Rust commands
                                          ├── audio input
                                          ├── transcription (whisper-rs)
                                          ├── speaker detection (sherpa-onnx)
                                          └── summaries (llama-cpp-2 or cloud API)
```

The UI sends commands and receives progress through Tauri without a local
HTTP server. The proposed core used ggml and Metal for speech and summaries,
and ONNX with Core ML for speakers. Users could opt into OpenAI or Anthropic
with their own API key (BYOK).

## 2. Proposed stack

| Layer | Choice | Notes |
|---|---|---|
| Frontend | Vite, React, TypeScript, Tailwind CSS v4 | React state, without shadcn or zustand. See [ADR-0006](../decisions/ADR-0006_フロントはViteでNextは不採用.md) for Next.js. |
| Shell | Tauri v2 in Rust | Windows, permissions, packaging and audio |
| Inference | whisper-rs, sherpa-onnx, llama-cpp-2 | Originally all in process |
| Voice activity detection (VAD) | Silero from whisper.cpp via `WhisperVadContext` | Run separately because `state.full()` skips VAD ([ADR-0008](../decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)) |
| Storage | SQLite via rusqlite or sqlx | History and settings |
| Cloud requests | reqwest | OpenAI or Anthropic |
| API keys | keyring | OS keychain |
| Shared types | Consider ts-rs | Generate TypeScript from Rust |
| Models | Whisper and Silero ggml, Nemotron diarization GGUF, pyannote segmentation 3.0 and TitaNet ONNX, GGUF summaries | Track versions in the models module |

The initial plan was to pin versions during project setup.

## 3. Process lifetime

Keep long jobs off the UI thread. Use workers or async tasks and support
cancellation. Consider resuming long transcriptions. The original single-process
design avoided child process monitoring, restarts and local port allocation.

## 4. UI and core communication

Use Tauri commands (`#[tauri::command]`) and events. Define request and response
types in Rust and generate TypeScript to prevent mismatches. Example interfaces follow.

| Kind | Name | Purpose |
|---|---|---|
| Command | `start_job(input, options)` | Start transcription or summarization and return `job_id` |
| Command | `cancel_job(job_id)` | Stop a running job |
| Command | `get_history()` / `get_recording(id)` | List history or load details |
| Command | `export(recording_id, format)` | Write Markdown, TXT or DOCX |
| Command | `set_provider(config)` / `set_api_key(provider, key)` | Configure the summary provider and key |
| Event | `job://progress` | Stream `{job_id, stage, percent}` |
| Event | `job://done` / `job://error` | Report completion or failure |

## 5. Data model

A recording ties together history, exports and summaries. Include speaker IDs
from phase 1 so phase 2 can replace single-speaker or unassigned values without
a schema change.

```
Recording (=Session, root)
  ├─ id, source_type(file|mic|live|system), audio_meta(duration, sample_rate, ...), created_at
  ├─ language_switches?  [{ at_ms, language(ja|en) }]   ← schema v13, NULL = no switch
  ├─ Transcript
  │    └─ Segment[]  { start, end, text, speaker_id }   ← links speech to a speaker
  ├─ Speaker[]       { id, label, display_name }
  ├─ Summary (=Minutes)  { template_id, content, action_items[] }
  │    └─ ActionItem[]   { text, assignee?, due?, done }
  └─ Job             { id, recording_id, stage, status, progress }

SummaryTemplate      { id, name, prompt, kind(minutes|summary|action_items) }
```

### Action items

Schema v12 (#337) derives `ActionItem.done` from `action_items.done_at`. A null
timestamp means the task is open. Only change items in the latest version of
each template, as shown in the detail view. If the text at the given position
has changed, `set_action_item_done` returns `error.action_item.changed` without
writing. Toggling a task keeps the summary current.

When rebuilding minutes, carry over the previous version's completion timestamp
for exact text matches. Undo restores the previous version with its original state.

`list_open_action_items()` fetches open items across recordings in one query (#342).
It returns `OpenActionItem[]` with `recording_id`, `recording_title`,
`recording_created_at`, `recording_source_type`, `template_id`, `index`, `text`,
`assignee` and `due`. Pass the recording ID, template ID, index and text directly
to `set_action_item_done`.

- Exclude old versions kept for undo. Show newest recordings first.
- Within each recording, show summary, minutes, action items and then custom
  templates in order of first creation.
- Treat all tasks as open when reading a database older than v12.
- The model produces free text for `due`. Do not use it for sorting or alerts.

## 6. Processing pipeline

Capture audio, detect speech with Silero, transcribe with Whisper, then
match speaker turns from sherpa-onnx to segment or word timestamps ([ADR-0005](../decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md)).
Boundary alignment needs tuning. Summarize locally or through BYOK.
The queue controls concurrency and reports `job://progress` at each stage.
Unload the transcription model before loading the summary model to fit 8 GB Macs.

### Language changes (ADR-0061)

`recordings.language_switches` (schema v13) takes precedence over settings.
Store up to 500 entries with `ja` or `en` and milliseconds from the first system
sample, or the first mic sample if there is no system track. Start at zero.
A null value means no switch. A single entry means the language differed from
the settings at the start or end. For the mic track of a meeting, subtract
`mic_offset_ms` and clamp at zero.

1. Look back up to ten seconds from a switch, stopping at the previous switch.
2. Find the last silence longer than 0.4 seconds in the VAD result. Split at
   the midpoint of the part inside that window.
3. Use the switch time itself if it falls in silence, no qualifying gap exists,
   or VAD is missing or fails.
4. Drop empty windows and join adjacent ones with the same language. Transcribe
   each with its language fixed and restore timestamps to the full timeline.
   Set `Transcript.language` to the language covering the most time.

### During a meeting (#365)

Start in the configured language. Each live caption window reads the current
language. `set_meeting_language(language)` accepts only `ja` and `en`, applies
immediately and leaves preferences unchanged. Without an active meeting it returns
`error.meeting.not_running`. The getter `meeting_language()` returns the language
or `None`.

Ignore repeated selections. Switching back within five seconds removes the last
change. Saving preferences counts as a switch if the effective language changes.
At stop, convert times to sample-relative milliseconds and save before queueing
jobs, even for audio-only saves. Leave the list empty if the language never
changed and settings still match. Keep the recording if saving switches fails.

## 7. Audio input

- **Files (phase 1)** — Use the Tauri picker and decode with bundled FFmpeg or Symphonia.
- **Microphone (phase 3)** — Request permission, provide controls and capture PCM.
- **Live capture (phase 4)** — Design separately for each OS. Prefer ScreenCaptureKit
  or Core Audio without virtual devices on macOS and WASAPI loopback on Windows.

For lectures and webinars (#347), pass `withoutMic: true` to `start_meeting_recording`.
Start system audio and live captions without opening the mic. At stop, use
the original flag to set `source_type` to `system` (`SourceType::System`).
A normal meeting with a silent mic stays `live`. The default title is “Mac audio”
(“Mac の音声” in Japanese). Transcription and speaker detection use `-system.wav`.
The free-text column needs no migration. Older readers treat `system` as a file.

## 8. Summary providers

The proposed `SummarizeProvider` trait supports local llama-cpp-2 with GGUF
by default, OpenAI and Anthropic with user keys, and Ollama when detected.
Store keys in the OS keychain using keyring. Test Japanese minutes on a Mac
before choosing a default. Compare quality, download size and speed.

## 9. Speaker diarization (phase 2)

Since [ADR-0070](../decisions/ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md) Nemotron tells up to
eight speakers apart in the `mojiroku-stt` program. The way below stays for larger meetings.

Run offline with sherpa-onnx. Combine the ONNX weights of pyannote
segmentation-3.0 with speaker embeddings and clustering. This avoids PyTorch.
Meetings rarely have a known speaker count, so use a clustering threshold.
Test it on real Japanese meetings alongside the diarization error rate.

If tuning fails, option C starts a small Python process for the full
pyannote.audio pipeline only when needed. Swap the diarization trait
implementation and keep Whisper and llama in Rust ([ADR-0004](../decisions/ADR-0004_話者分離はsherpa-onnxで実現.md)).

### 9.1 Correct a speaker on one turn (#19, first increment)

| Action | Scope | Command |
|---|---|---|
| Rename | Change the display name for the entire group, e.g. S1 becomes Tanaka | `rename_speaker` |
| Reassign | Move one line from S2 to S1 | `set_segment_speaker` |
| Split | Move one line from S2 to a new S3 | `set_segment_new_speaker` |

Identify a line by `(recording_id, idx)`. The index comes from `enumerate()`
in `insert_segments` and reaches clients as `Segment.idx`. Update only that
line's `segments.speaker_id`.

For a split, create the speaker, move the line and mark summaries stale in
one transaction. Hide the action on a speaker's only line. Do not move the
meeting owner's own line (`error.segment.self_speaker`).

Start numbering after the current speaker count, excluding `self`. Use the
same number for the ID and label. Skip numbers reserved by existing labels,
voiceprints or library links. If the recording has a self row or remote
participant labels, follow the remote numbering pattern (`相手N` in Japanese).
Otherwise use the speaker pattern (`話者N`). Match the language of existing
labels, falling back to the self label (“You” or “あなた”).

Both commands return `SegmentSpeakerChange { changed, removed_speaker_id }`
through Tauri. Selecting the current speaker returns `changed: false` and
writes nothing. Use this result to show the stale summary warning. The UI's
cached speaker may be out of sync with the database.

#### Rules for changes

- Reject IDs missing from the recording's `speakers` table. Otherwise a speaker
  could appear in the transcript but be missing from the rename controls.
- Keep a speaker's row, voiceprint and library link after the last line moves
  so the user can reverse the change. One exception applies to manual speakers
  (`speakers.manual = 1`, schema v9). If no lines, name, voiceprint or link
  remain, delete the row in the same transaction and return `removed_speaker_id`
  so the UI can remove the chip (#260).
- Filter export headers with `speakingSpeakerNames` in `frontend/src/lib/types.ts`.
  Keep speakers with no lines available in the correction dialog and SpeakerPanel.
- Mark summaries stale only after a real change. They may mention names and can
  take minutes to regenerate. Leave `rec_fts` alone because it indexes only text.
- Reject edits with `error.segment.busy` during queued or running transcription
  or speaker jobs. These jobs could overwrite corrections when they finish.
- Return keys beginning with `error.`. The command helper `core_err` strips the
  `CoreError` display prefix. Otherwise `translateError` splits at the first
  `": "`, reads `db error` as the key and shows English in the Japanese UI.

#### Correction history (schema v11, #332)

In `store/correction.rs`, save one `speaker_corrections` row per
`(recording_id, idx)`. The original speaker is `predicted` and the user's
choice is `corrected`. Null means no speaker.

- Both reassignment commands write the correction with the segment in one transaction.
- Further edits update only `corrected`. Returning to the prediction removes the
  row. Selecting the current value does nothing.
- `replace_transcript` clears corrections in the same transaction because an
  index can now refer to different text. Deleting a recording cascades to its corrections.
- Read in index order with `SqliteStore::speaker_corrections(recording_id)`.

#### Keep corrections when detecting speakers again (ADR-0060)

`replace_speaker_assignments` replaces all assignments (ADR-0024). In the same
transaction, `store::correction::carry` maps each correction to the new speaker ID.

1. Match by self, display name, majority of uncorrected lines, then voiceprint.
2. Preserve unmatched people as manual speakers with the same display name.
   Leave deliberately unassigned lines unassigned.
3. Update the stored IDs and use the new prediction for `predicted`. For moves
   to or from `self`, use the original predicted person's new ID or null if missing.

Corrections made before v11 have no history and are lost on the next pass.

## 10. Model storage

Cache first-use downloads in the app data directory. Offer model selection.
Measure memory per model, total size and download time. Initial estimates were
1–3 GB for Whisper, several GB for GGUF and several hundred MB for sherpa.

**Settings → AI models → Storage → Clean up** removes unused models (#225).
`mojiroku_core::models::storage` protects the following files.

- Turbo for meetings, VAD, the segmentation model and the voiceprint model
- Nemotron, unless Settings and every queued job choose the way for more than eight people
- The selected transcription model and models captured by queued or running jobs
- The model for the next summary and title
- The translation model during a meeting and any active downloads

When removing a model, remove its partial `.part` download too.

## 11. Frontend

From Home, import audio, follow progress and review the transcript and minutes.
Provide History and Settings. Start with React state and group Tauri calls
and event handlers in `lib/`. See §4 for the proposed type generation.

## 12. Persistence

Store history, summaries and segments under each recording in SQLite (rusqlite)
in the OS app data directory. The proposal includes a privacy setting for
retaining original audio.

## 13. Security and permissions

Grant only the file, microphone and screen recording capabilities needed in
Tauri v2. Store provider keys in keyring. Direct IPC avoids a localhost HTTP
authentication endpoint for the UI.

## 14. Packaging

Build one signed Tauri bundle per OS and notarize on macOS. Include the
platform's ONNX Runtime and ggml binaries. The original open question was
whether to ship models or download on first use. Avoid packaging Python
and PyTorch with PyInstaller ([ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md)).

## 15. Errors and logs

Explain missing models, insufficient memory, decoding failures and provider
authentication errors to users. Rotate local logs and protect history during
crash recovery.

## 16. Testing

- Use Vitest for frontend logic and state.
- Run `cargo test` in mojiroku-core with short audio samples for transcription,
  speaker matching and the full pipeline.
- Test Tauri commands together in src-tauri.
- Evaluate speaker thresholds and default GGUF quality separately on real hardware.
