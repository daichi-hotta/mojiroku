# mojiroku technical specification

Initial design specification from June 24, 2026, with later implementation notes. Where the initial proposal changed, see `src-tauri/src/commands/` and the [decision records](../decisions/) for shipped behavior.
[Requirements](../product/requirements.md) · [Architecture](architecture.md) · [Decisions](../decisions/)

## 1. System overview

The initial design ran all ML models in one Rust process. [ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md) later moved `llama.cpp` into a separate sidecar binary (`crates/mojiroku-llm`) to avoid ggml symbol collisions with `whisper.cpp`.

```text
Vite + React  ← Tauri invoke / event →  Rust commands
                                          ├── audio input
                                          ├── transcription (whisper-rs)
                                          ├── speaker detection (sherpa-onnx)
                                          └── summaries (mojiroku-llm sidecar or cloud API)
```

The UI communicates with Rust via Tauri commands and events without a local HTTP server. Local inference uses ggml/Metal for speech and summaries, and ONNX Runtime for diarization. Users can optionally supply an OpenAI or Anthropic API key (BYOK) for cloud summaries.

## 2. Technology stack

| Layer | Choice | Notes |
|---|---|---|
| Frontend | Vite, React, TypeScript, Tailwind CSS v4 | Plain React state (no shadcn or zustand). See [ADR-0006](../decisions/ADR-0006_フロントはViteでNextは不採用.md). |
| Shell | Tauri v2 in Rust | Windows, permissions, packaging, and audio capture |
| Inference | `whisper-rs`, `sherpa-onnx`, `llama-cpp-2` (`mojiroku-llm`), `transcribe.cpp` (`mojiroku-stt`) | `llama-cpp-2` ([ADR-0007](../decisions/ADR-0007_要約llamaを別バイナリsidecarに分離.md)) and `transcribe.cpp` ([ADR-0066](../decisions/ADR-0066_Offer_Cohere_Transcribe_as_a_trial_choice_in_its_own_process.md)) stay in separate sidecar binaries to avoid ggml symbol collisions |
| Voice activity detection (VAD) | Silero from `whisper.cpp` via `WhisperVadContext` | Run separately because `state.full()` skips VAD ([ADR-0008](../decisions/ADR-0008_VADはwhisper内蔵Sileroを独立適用.md)) |
| Storage | SQLite via `rusqlite` | History, jobs, and speakers (WAL + FTS5); user settings live in `settings.json`, not SQLite |
| Cloud requests | `ureq` / HTTP client | Optional OpenAI or Anthropic API calls |
| API keys | `keyring` | OS keychain |
| Models | Whisper and Silero ggml, Nemotron diarization GGUF, pyannote segmentation 3.0 and TitaNet ONNX, GGUF summaries | Managed by the core models module |

## 3. Process lifetime

Keep long-running ML work off the UI thread using background workers and cooperative cancellation ([ADR-0046](../decisions/ADR-0046_Cancel_running_jobs_cooperatively.md)). Running `whisper-rs` and `sherpa-onnx` in-process avoids managing local HTTP ports.

## 4. UI and core communication

Use Tauri commands (`#[tauri::command]`) and events. The table below shows example interfaces from the initial design proposal; see `src-tauri/src/commands/` for current shipped command and event names (for example, `job://update`).

| Kind | Name | Purpose |
|---|---|---|
| Command | `start_job(input, options)` | Start transcription or summarization and return `job_id` |
| Command | `cancel_job(job_id)` | Stop a running job |
| Command | `get_history()` / `get_recording(id)` | List history or load details |
| Command | `export(recording_id, format)` | Export Markdown, TXT, Word (DOCX), SRT, or PDF |
| Command | `set_provider(config)` / `set_api_key(provider, key)` | Configure the summary provider and key |
| Event | `job://progress` | Stream `{job_id, stage, percent}` |
| Event | `job://done` / `job://error` | Report completion or failure |

## 5. Data model

A recording ties together history, exports, speakers, and summaries.

```text
Recording (=Session, root)
  ├─ id, source_type(file|mic|live|system), audio_meta(duration, sample_rate, ...), created_at
  ├─ language_switches?  [{ at_ms, language(ja|en) }]   ← schema v13, NULL = no switch
  ├─ participants?   [name]                          ← schema v15, in the order entered
  ├─ note?           text                            ← schema v18, written by the user
  ├─ tags?           [name]                          ← schema v20, in the order entered
  ├─ Transcript
  │    └─ Segment[]  { start, end, text, speaker_id }   ← links speech to a speaker
  ├─ Speaker[]       { id, label, display_name }
  ├─ Summary (=Minutes)  { template_id, content, action_items[] }
  │    └─ ActionItem[]   { text, assignee?, due?, done }
  └─ Job             { id, recording_id, stage, status, progress }

SummaryTemplate      { id, name, prompt, kind(minutes|summary|action_items) }
```

### Participants

`recording_participants` (schema v15, #489) keeps the names of the people who took part, up to 30 names of up to 50 characters. `set_participants` replaces the whole list. A name with an `@` is refused so that no mail address is stored. When a recording has a list, a voice without a name is named automatically only after a person on it or after the user (#545, ADR-0058). Whisper gets the names as terms, after those from Settings, so that it writes them right (#481, ADR-0059).

### Note of the user

`recording_notes` (schema v18, #644) keeps what the user wrote by hand to a recording, up to 20,000 characters, as it was written. `get_recording_note` reads it (empty without one), `set_recording_note` replaces it, and a text of only white space removes it. Transcribing or telling speakers apart again keeps it; deleting the recording deletes it. The search in the history of the app finds its words, after all other hits. The note stays on this computer: no AI, no export and no MCP client reads it, and the search for MCP (`search_recordings_any`) neither finds nor shows it.

While a recording runs, the screen holds the note, and the commands that stop it save it with the recording. A note that they could not save is still on the page of the recording, which saves while the user writes. 「時刻を入れる」 puts the moment of the recording at the start of a line, as `[12:34] `. The moment comes from the sound recorded so far (`recording_position`), because the clock goes on while the computer sleeps. The page of the recording shows a button for each such line that plays from there (`frontend/src/lib/noteTimes.ts`). The brackets keep a time of day apart, and the note stays plain text.

### Folder for minutes

With a folder chosen in Settings, new or corrected minutes are saved there as Markdown with the transcript (ADR-0092), and so are those of recordings chosen in the history. `choose_minutes_folder` asks for it, `forget_minutes_folder` gives it up, `owe_minutes_file` notes that a file has to be written, and `save_minutes_file` writes the file of one recording. `minutes_files` (schema v19) remembers the name and the hash of each file, so that a file changed by hand stays as it is. `minutes_files_owed` (schema v20) holds the recordings whose file is not written yet, for each folder and with the number of the last change (`owed_minutes_files`).

`recording_tags` (schema v20) keeps up to 10 tags of up to 30 characters for a recording, in the order entered. `set_tag` puts one on or takes it off, `list_tags` returns every tag in use, and a tag that differs only in width or capitals from one in use takes its spelling. A leading `#` is removed. The history filters by one tag at a time, by a person of the speaker library (`RecordingRow.people`, opened from the library), and puts a tag on all chosen recordings or takes it off. Tags go into the front matter of the Markdown export and of the file in the folder, and to no AI, MCP client or other export.

### Questions about several meetings

`ask_meetings` takes recordings with their day and title, the oldest first, and answers from their newest minutes with the local summary model (ADR-0096). It returns the text with numbers in brackets, the recording behind each number, whether an answer was found, how many of the oldest recordings were left out (`meetings::MAX_BYTES`), and whether the model skipped a part of the others. `cancel_ask` and `ask://progress` name such a question by the ids, each with a `+` in front.

### Remove a passage

The user chooses the first and the last line in the transcript, and `remove_passage` takes out what is between them (ADR-0095). `frontend/src/features/detail/passage.ts` adds lines that overlap and reaches to the lines around. The command writes silence into every audio file of the recording, then deletes the lines, live captions and translations of that time, and people who spoke only then with their voiceprints. Somebody who was heard but got no line goes too, or only their voiceprint if the user gave them a line since. Answers to questions about the recording are dropped, and a running question is cancelled. Without a line after the passage, `endMs` is null and the silence goes to the end of the audio. It takes the number of lines that the user saw, and refuses with `error.segment.changed` when it is another one. `error.passage.lines` says that the audio is silent and only the lines are left to delete, and `error.passage.half` that a part of the audio is silent and the rest failed. Doing it again finishes both. An audio file that is neither WAV nor FLAC is refused with `error.passage.format`. `recording_audio_exports` says with `canCut` whether the menu offers it, which also needs 16-bit samples. A recording without audio only loses the lines. Minutes that stay get `summaries.before_removal` (schema v21), and the next version of them takes their place without an undo (`undo` of `summarize` and `edit_summary` is false then). When it ends, `passageSettled` tells every open page of the recording.

### Backup

`make_backup` asks for a place and makes the folder `mojiroku YYYY-MM-DD` there, with `mojiroku.db`, `terms-and-templates.json` and, if wanted, `recordings/` (ADR-0094). `open_backup` asks for such a folder and returns how many of its recordings, terms and summary templates are not in the app, how many of those recordings have no audio in it, how many terms and templates have no room here, and whether those of the backup or those here cannot be read, now or when the backup was made. `restore_backup` adds the missing ones and returns how many terms and templates it added, and `close_backup` forgets it. `backup://progress` tells how many bytes are copied, and `stop_backup` stops the copy. One of them runs at a time.

### Action items

Schema v12 (#337) derives `ActionItem.done` from `action_items.done_at` (null means open). Edits apply only to the latest version of each template shown in the detail view. If the text at the given index changed, `set_action_item_done` returns `error.action_item.changed` without writing. Toggling a task does not mark the summary stale.

When regenerating minutes, carry over `done_at` for exact text matches. Undo restores the previous version with its original completion state.

`edit_summary` saves minutes corrected by hand as a new version (#590), so the same undo takes the edit back. It writes nothing and returns `error.summary.changed` when the newest version no longer has the text the user started from, `error.summary.empty` for white space alone, or `error.summary.busy` while a summary of the recording is being made. The new version keeps the `stale` number. For the `minutes` template, the to-dos are read again from the text when the edit changed them there; otherwise the stored ones stay as they are. An unchanged to-do keeps its tick. A corrected one (another date or owner, or a small change of the text with the same owner) keeps it only when a single to-do before and a single one after match each other; when it is unclear which to-do is meant, it stays open.

`list_open_action_items()` fetches open items across all recordings in one query (#342), returning `OpenActionItem[]` (`recording_id`, `recording_title`, `recording_created_at`, `recording_source_type`, `recording_duration_ms`, `template_id`, `index`, `text`, `assignee`, `people`, `owner_is_clear`, `due`). `people` is for the filter on Home and holds everybody whom the free text in `assignee` can mean: the user as `self`, a whole team as `everyone`, and the speakers with a name, also by a family name and also of other recordings. Text that fits two people has both. `owner_is_clear` is false when the text says more than that: others whom the minutes name, speakers without a name, a name that was changed after the minutes were made or that only another recording has, a name that can also be a longer one of another recording, a title alone, a Japanese name in Latin letters, or parts of two names beside each other; and for all to-dos of minutes that are out of date (`stale` 1 or 2). People with the same name are one person here, also the user. Home offers those to-dos below the list of everybody who is not in `people`. Of the choice on Home only "Me" is kept after a restart, so that no name of others is stored there. Pass `recording_id`, `template_id`, `index`, and `text` directly to `set_action_item_done`.

- Exclude old versions kept for undo, and sort newest recordings first.
- Within each recording, order by summary, minutes, action items, then custom templates by first creation.
- Treat all tasks as open when reading databases older than v12.
- `due` is model-generated free text; do not use it for sorting or alerts.

## 6. Processing pipeline

Capture audio, extract speech with Silero VAD, transcribe with Whisper, align speaker turns from `sherpa-onnx` to segment timestamps ([ADR-0005](../decisions/ADR-0005_STTエンジンにwhisper-cppを採用.md)), and summarize locally or via BYOK. The job queue serializes heavy ML stages and emits `job://update`. Unload the transcription model before loading the summary model to fit 8 GB Macs.

A recording with live captions was transcribed twice. Words that only the captions have are added to the final transcript, for each track on its own and before speaker turns are aligned; nothing is removed or replaced ([ADR-0077](../decisions/ADR-0077_Add_words_to_the_final_transcript_that_only_the_live_captions_have.md)).

### Language changes (ADR-0061)

`recordings.language_switches` (schema v13) overrides settings. Store up to 500 entries containing `ja` or `en` and milliseconds from the first system sample (or first mic sample if there is no system track), starting at zero. Null means no switch; a single entry means the language differed from settings at the start or end. For a meeting's mic track, subtract `mic_offset_ms` and clamp at zero.

1. Look back up to 10 seconds from a switch, stopping at the previous switch.
2. Find the last VAD silence longer than 0.4 seconds and split at the midpoint of the part inside that window.
3. Fall back to the switch timestamp if it falls inside silence, no qualifying gap exists, or VAD is unavailable.
4. Drop empty windows, merge adjacent same-language windows, transcribe each window with its fixed language, and restore timestamps to the full timeline. Set `Transcript.language` to the language covering the most audio.

### While recording (#365)

This applies to meetings and to microphone recordings (#473). Start in the configured language. Each live caption window reads the active language. `set_meeting_language(language)` accepts only `ja` or `en`, applies immediately without changing saved settings, and returns `error.meeting.not_running` if nothing is recorded. `meeting_language()` returns the active language or `None`.

Ignore repeated selections, and drop the previous switch if the user switches back within 5 seconds. Saving preferences counts as a switch if the effective language changes. On stop, convert timestamps to sample-relative milliseconds and persist them before queuing jobs (even for audio-only saves). Leave the list empty if the language never changed and still matches settings. Keep the recording even if saving switches fails.

## 7. Audio input

| Source | Behavior |
|---|---|
| Files | Open via Tauri file picker and decode with Symphonia (or bundled decoder). |
| Microphone | Request macOS microphone permission and capture PCM directly to disk spool ([ADR-0023](../decisions/ADR-0023_録音PCMのspool化.md)). Live captions, their translation and the meeting screen work as in a meeting, in one column ([ADR-0073](../decisions/ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)). |
| Live meeting | Capture system audio via ScreenCaptureKit on macOS ([ADR-0017](../decisions/ADR-0017_会議モードのシステム音声キャプチャ.md)) alongside optional mic capture. |

The menu bar icon starts a meeting recording, and stops and saves any running recording (#630). The screens own the recording: a click shows the window and emits `tray://record` with `true` to start or `false` to stop, and a click that no longer fits the state does nothing. The app reports what the entry offers with `set_tray_recording(recording, paused, enabled)`; it is disabled while a recording starts or is saved. While a recording runs, a second entry pauses and resumes it with `tray://pause`, without the window. While somebody types text that only the screen has, such as a summary template (`lib/unsavedText.ts`), the start and the stop open no other page: a message says what happened and offers to open it.

Keys chosen in Settings (`record_shortcut`, empty by default) start a meeting recording, or stop and save the running one, from any app. `src-tauri/src/shortcuts.rs` registers them next to the keys of dictation; the same keys cannot serve both, and keys that type a letter are refused.

For lectures and webinars (#347), pass `withoutMic: true` to `start_meeting_recording`. System audio and live captions run without opening the mic. On stop, `source_type` is stored as `system` (`SourceType::System`), while a normal meeting with a muted mic stays `live`. The default title is "Mac audio" ("Mac の音声" in Japanese). Transcription and diarization run on the system track. Because `source_type` is free text, no migration is required; older readers treat `system` as `file`.

「一時停止」 (Pause) leaves out the sound of the running recording until 「再開」 (Resume): the app stores silence in its place ([ADR-0091](../decisions/ADR-0091_Record_silence_during_a_pause.md)).

When the live captions have shown nothing new for 15 minutes, a notification asks once whether the recording was forgotten. The time starts again when somebody talks, after a pause, and when the captions could not follow. Without the caption model there is no such notification.

While the job queue is empty and nothing is recorded, the app replaces `<id>-mic.wav` and `<id>-system.wav` by FLAC files with the same samples, one at a time (`smaller_tracks.rs`, [ADR-0090](../decisions/ADR-0090_Keep_the_tracks_of_a_meeting_as_FLAC.md)). Look a track up with `audio_storage::track`, which knows both names. The file for playback, `<id>.wav`, stays.

## 8. Summary providers

Local summaries run the `mojiroku-llm` GGUF sidecar directly (spawned from `src-tauri/src/commands/transcription.rs`). Cloud providers (OpenAI and Anthropic) implement the `SummarizeProvider` trait (`crates/mojiroku-core/src/summarize/byok.rs`) using API keys stored in the OS keychain (`keyring`).

## 9. Speaker diarization

Since [ADR-0070](../decisions/ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md), Nemotron separates up to eight speakers in `mojiroku-stt` by default. The `sherpa-onnx` path below remains for meetings with more than eight speakers and as a fallback when Nemotron cannot be downloaded.

Run offline with `sherpa-onnx` combining pyannote segmentation-3.0 ONNX weights with TitaNet embeddings and clustering, avoiding PyTorch ([ADR-0004](../decisions/ADR-0004_話者分離はsherpa-onnxで実現.md), [ADR-0028](../decisions/ADR-0028_話者分離segmentationをpyannoteに差し替え.md)). Because meetings rarely have a known speaker count, clustering uses a tuned threshold evaluated on real Japanese meetings. If `sherpa-onnx` ever proves insufficient, the diarization trait allows swapping in a separate Python `pyannote.audio` process while keeping Whisper and llama in Rust.

In a meeting with two tracks the microphone's track belongs to the user (`self`), unless Nemotron finds more people at it. Then the loudest one is the user, and the others are 「同席者」 ("In-room") speakers ([ADR-0085](../decisions/ADR-0085_Tell_people_at_one_microphone_apart_in_an_online_meeting.md)).

### 9.1 Correct a speaker on one turn (#19, first increment)

| Action | Scope | Command |
|---|---|---|
| Rename | Change the display name for every line of a speaker (e.g. S1 to Tanaka), and in the saved minutes (ADR-0082) | `rename_speaker` |
| Reassign | Move one line from S2 to S1 | `set_segment_speaker` |
| Split | Move one line from S2 to a new S3 | `set_segment_new_speaker` |
| Join | Give all lines, the name, the voiceprint, and the library link of S3 to S1, and remove S3 (#602) | `merge_speakers` |

Each line is identified by `(recording_id, idx)`, where `idx` comes from `enumerate()` in `insert_segments` and is exposed as `Segment.idx`. Reassignment updates only that row's `segments.speaker_id`.

A split creates the new speaker, moves the line, and marks summaries stale in one transaction. Hide split on a speaker's only line, and block moving the user's own (`self`) line with `error.segment.self_speaker`.

New speaker numbering starts after the current non-`self` speaker count, using the same number for ID and label while skipping numbers reserved by existing labels, voiceprints, or library links. A split from a line of somebody in the same room uses the in-room pattern (`同席者N`, ADR-0085). Other recordings with a `self` row or remote labels use the remote pattern (`相手N` in Japanese); the rest use the speaker pattern (`話者N`). Follow the language of existing labels, falling back to the `self` label ("You" or "あなた").

Both commands return `SegmentSpeakerChange { changed, removed_speaker_id }`. Selecting the current speaker returns `changed: false` without writing, so the UI shows the stale-summary banner only on actual database changes.

A join (`store/speaker_merge.rs`) is one transaction. The name and the link that S1 already has stay. Only when S1 has no name and takes the one of S3, its link goes unless that library person has the same name. The link of S3 moves only when S1 takes the name of S3 or already has the name of S3 or of that library person (spaces do not count, see `person_key`); otherwise it goes, because the voice would count as somebody else in other recordings. The voiceprints are averaged by duration. In the minutes the name of S1 replaces the labels of both. Without a name the text stays as it is, and minutes with a label of S3 get `stale` 1. S1 counts as made by hand only when both were. Hand corrections of both follow and keep their lines on S1 (ADR-0060). The join itself records none, and a new detection does not keep it. `error.speaker.cannot_merge` refuses `self`, and somebody in the same room with somebody who is not (ADR-0085). The screen offers the join after a name was saved or confirmed that exactly one other speaker has, unless it would be refused (#606).

#### Rules for changes

- Reject speaker IDs absent from the recording's `speakers` table so transcripts cannot reference un-renamable speakers.
- Keep a speaker's row, voiceprint, and library link even after its last line moves so the edit is reversible. Exception: delete a manual speaker (`speakers.manual = 1`, schema v9) in the same transaction and return `removed_speaker_id` if no lines, name, voiceprint, or link remain (#260).
- Filter export headers with `speakingSpeakerNames` in `frontend/src/lib/types.ts`, while keeping zero-line speakers selectable in the correction dialog and `SpeakerPanel`.
- Mark summaries stale only after an actual change; leave `rec_fts` untouched because it indexes text only.
- Reject edits with `error.segment.busy` while transcription or diarization jobs are queued or running so background jobs do not overwrite user edits.
- Return error keys prefixed with `error.`. The `core_err` helper strips the `CoreError` display prefix; otherwise `translateError` splits at `": "` and falls back to raw English in the Japanese UI.

#### Correction history (schema v11, #332)

`store/correction.rs` stores one `speaker_corrections` row per `(recording_id, idx)` with `predicted` (original speaker, null if unassigned) and `corrected` (user choice, null if unassigned).

- Both reassignment commands persist the correction in the same transaction as the segment update.
- Subsequent edits update `corrected`; reverting to `predicted` deletes the row; no-op edits do nothing.
- `replace_transcript` clears corrections in the same transaction because segment indices may shift; deleting a recording cascades to its corrections.
- Read corrections in index order with `SqliteStore::speaker_corrections(recording_id)`.

#### Keep corrections when detecting speakers again (ADR-0060)

`replace_speaker_assignments` replaces all assignments (ADR-0024). In the same transaction, `store::correction::carry` remaps each correction to the new speaker IDs:

1. Match speakers by `self`, display name, majority of uncorrected lines, then voiceprint.
2. Keep unmatched people as manual speakers with the same display name, and keep deliberately unassigned lines unassigned.
3. Update stored IDs and set `predicted` to the new assignment. For moves from one track to the other, use the original predicted person's new ID (or null if absent, ADR-0085).

Corrections recorded before schema v11 have no history and are not preserved on re-diarization.

## 10. Model storage

Download models on first use into the OS app data directory and offer model selection. Measure memory per model, total size, and first-run download time (initial estimates: 1 to 3 GB for Whisper, several GB for GGUF, and several hundred MB for `sherpa-onnx`). **Settings → AI models → Storage → Clean up** removes unused cached models (#225), while `mojiroku_core::models::storage` protects the following files.

- Whisper turbo (for meetings), Silero VAD, the segmentation model, and the voiceprint model
- Nemotron, unless Settings and every queued job select the pyannote path for more than eight speakers
- The active transcription model and any model referenced by queued or running jobs
- The model needed for the next summary and auto-title
- The translation model during an active meeting or microphone recording, plus any active download

Deleting a model also deletes its partial `.part` file.

## 11. Frontend

Home provides audio import, live recording, progress tracking, and transcript/minutes review alongside History and Settings. Group Tauri command calls and event listeners under `frontend/src/lib/`.

## 12. Persistence

Persist recordings, transcripts, speakers, summaries, and jobs in SQLite (`rusqlite`) inside the OS app data directory.

## 13. Security and permissions

Grant only the file, microphone, and screen recording capabilities needed in Tauri v2. Store cloud provider keys in the OS keychain via `keyring`.

## 14. Packaging

Build a signed, notarized Tauri macOS bundle including platform ONNX Runtime and ggml sidecar binaries, without bundling Python or PyTorch ([ADR-0003](../decisions/ADR-0003_MLをRust単一ランタイムに集約.md), [ADR-0022](../decisions/ADR-0022_AppleDeveloperID署名とnotarization.md)).

## 15. Errors and logs

Surface actionable errors for missing models, insufficient memory, decoding failures, and provider auth errors. Rotate local logs and protect SQLite history during crash recovery.

## 16. Testing

- Run Vitest for frontend logic and state, plus Playwright E2E against the fake backend.
- Run `cargo test --workspace` for `mojiroku-core` and Tauri command integration.
- Evaluate speaker thresholds and default GGUF summary quality on real Apple Silicon hardware.
