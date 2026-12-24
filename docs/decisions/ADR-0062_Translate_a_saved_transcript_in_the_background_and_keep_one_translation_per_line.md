# ADR-0062: Translate a saved transcript in the background and keep one translation per line

- Date: 2026-12-23
- Status: Accepted
- Amends: [ADR-0024](ADR-0024_バックグラウンドジョブ基盤.md),
  [ADR-0046](ADR-0046_Cancel_running_jobs_cooperatively.md)
- Amended by: [ADR-0071](ADR-0071_Translate_a_transcript_line_with_the_lines_said_just_before_it.md),
  [ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)
- Related: [#40](https://github.com/daichi-hotta/mojiroku/issues/40),
  [ADR-0037](ADR-0037_Optional_local_live_translation.md),
  [ADR-0038](ADR-0038_Background_model_downloads_and_saved_live_translations.md)

## Context

A user can read translations only for a meeting that was translated while it ran. Those rows belong
to the live captions and not to the final transcript (ADR-0038). An imported file, or a meeting
without live translation, has none. The detail view holds a mock in its place since v0.5.

Live translation starts the sidecar once per caption, and each start loads a 5.7 GB model. A
one-hour meeting has several hundred lines, so that way does not fit a whole transcript.

## Decision

- **The user starts it with a button in the transcript.** It translates the whole transcript in the
  background, and each finished line appears under its original.
- **It uses the model of live translation**, Qwen3.5-9B, with the same limit of 16 GiB of memory.
  Its quality was measured (ADR-0037), and a user of live translation has the file already. The 9B
  summary model is the same file under another name. ADR-0037 keeps the two apart, so that a
  download for one never changes the other. Where one of them is on the disk, the app copies it
  instead of downloading the same 5.7 GB again.
- **The model is complete before the job is queued.** Without it, the button names the size and
  starts the download of ADR-0038. The job itself never downloads, because it would hold the permit
  for heavy work meanwhile. Settings does not delete the file while a translation waits or runs.
- The languages are Japanese and English (ADR-0051). The first choice is the language that the
  transcript is not in.
- `mojiroku-llm --translate-lines` loads the model once and answers line by line. Each line is
  translated alone, by the prompt and the output format of live translation.
- **A translation belongs to the exact text of a line.** The table `segment_translations` (schema
  v14) has the key recording, target language and source text. A corrected line has no translation
  until the next run. Renumbered lines need no alignment, and a repeated line is translated once.
- **The table never holds a text that is no longer in the transcript.** A correction and a new
  transcription delete such rows in their own transaction. Saving a translation checks in its
  transaction that the transcript still has the source text, and saves nothing otherwise, so a
  correction during the run leaves no row behind. The saved live captions, their translations and
  summaries keep their own copies as before (ADR-0038, ADR-0048).
- A line that is already in the target language is stored with its own text. It counts as done, and
  the screen shows nothing under it. This covers a meeting with both languages (ADR-0061).
- **It is a job of the queue (ADR-0024) that gives way to everything else.** `next_pending_job`
  returns a translation only when no job of another kind waits. A running translation stops within a
  second and goes back into the queue when one of these happens:
  - A job of another kind arrives.
  - Anything waits for the permit for heavy work, such as a summary or a title. The semaphore does
    not show its waiters, so `acquire_heavy_job_for`, which all of them use, counts them. The count
    also goes down when a waiter gives up.
  - A dictation (ADR-0065) starts. The microphone opens at once. Once the press is neither a
    shortcut nor too short, the dictation counts as a waiter until it has the permit. Whisper loads
    only then, after at most 5 seconds, or the dictation ends as busy. `run_one_job` sets a flag
    while a translation holds the permit, so that dictation waits only for a translation. It is
    refused at once when other work holds the permit, and its wait ends early when other work
    takes the permit after the translation (Issue #458).
  - A meeting begins. Live captions skip their turn while the permit is taken.
- **It does not start while a meeting is being recorded.** The worker checks this, not the store. It
  looks again every few seconds, because a discarded meeting puts no job into the queue that would
  wake it. All these reasons are checked once more after the job has the permit and before the
  sidecar starts, because a meeting can begin while the job waits.
- Two translations run one after the other and do not give way to each other. Deleting the recording
  ends its translation.
- The job does not mark the recording as "in progress", like a title job. The kind is left out of
  `active_job_row` (which `refuse_while_busy` uses), `list_recording_rows` and `list_jobs`, and the
  screen keeps it out of the state of the recording. Reading, playing and correcting lines go on as
  usual. The command that returns the translations of a recording also returns its waiting or running
  translation job, so the progress and Stop have the job ID.
- **Each line is saved when its answer arrives.** To stop, for any of the reasons above or by the
  user, the app kills the sidecar and waits for its end before it releases the permit. The line in
  progress is lost and the finished lines stay, also after an error or a restart. The next run
  translates only what is missing. This differs from ADR-0046, where a stopped job has written
  nothing: a transcript is whole or useless, but each translated line is useful alone.
- A line that fails is not stored. The original stays alone, and after the run the header says how
  many lines have no translation and offers to translate those.
- Export, search, summaries and MCP keep using the original only.

## Alternatives

- **Translate only the visible lines:** it starts faster, but each scroll would load the model again,
  or keep 6 GB in memory while the user reads.
- **Columns in `segments`:** a new transcript replaces these rows, so every line would be translated
  again, also the unchanged ones.
- **Translate with the summary model that the user has chosen:** with the 9B model it would be the
  same. The 4B model mistranslated technical terms, and Qwen2.5-7B put Chinese into the Japanese
  (ADR-0037).
- **A fixed number of lines per run of the sidecar:** a summary or live captions would wait for the
  rest of the batch, and the model would load again for each batch even when nothing else waits.

## Consequences

- The time for a long transcript is not measured yet. ADR-0037 has about 1.3 s per line on an M4 Max,
  with the loading of the model in it. A Mac with 16 GB is slower, so the header shows the progress.
- A sentence that Whisper split into two lines is translated in two parts, without knowing the other.
- An older `mojiroku-mcp` refuses a database with schema v14, as with every new schema version.

## Update: live captions wait in line (2026-12-24, #472)

Live captions no longer skip a turn while other heavy work holds the permit. They wait for it and keep up
to 28 seconds of audio meanwhile
([ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)).

A recording of only the microphone has live captions too (#473). For this translation it counts as a
meeting: the translation stops when the recording begins, goes back into the queue and does not start
while it runs.
