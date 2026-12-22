# ADR-0062: Translate a saved transcript in the background and keep one translation per line

- Date: 2026-12-23
- Status: Accepted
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
  Its quality was measured (ADR-0037), and nobody downloads a second model. Without the model on
  the disk, the button names the size and starts the download of ADR-0038.
- The languages are Japanese and English (ADR-0051). The first choice is the language that the
  transcript is not in.
- `mojiroku-llm --translate-lines` loads the model once and answers line by line. Each line is
  translated alone, by the prompt and the output format of live translation.
- **A translation belongs to the exact text of a line.** The table `segment_translations` (schema
  v14) has the key recording, target language and source text. A corrected line has no translation
  until the next run. Renumbered lines need no alignment, and a repeated line is translated once.
- When a line is corrected or the recording is transcribed again, the translations of texts that are
  no longer in the transcript are deleted in the same transaction. A name that the user removed
  from the transcript must not stay in the database.
- A line that is already in the target language is stored with its own text. It counts as done, and
  the screen shows nothing under it. This covers a meeting with both languages (ADR-0061).
- **It is a job of the queue (ADR-0024) that lets others go first.** The queue takes it only when no
  other job waits. It handles 50 lines per run of the sidecar and then releases the permit for heavy
  work. When another job waits at that point, the translation goes back into the queue.
- The job does not mark the recording as "in progress". Reading, playing and correcting lines go on
  as usual, because the result is matched by text.
- Stop keeps the finished lines, and so does an error or a restart of the app. The next run
  translates only what is missing.
- A line that fails is not stored. The original stays alone, and after the run the header says how
  many lines have no translation and offers to translate those.
- Export, search, summaries and MCP keep using the original only.

## Alternatives

- **Translate only the visible lines:** it starts faster, but each scroll would load the model again,
  or keep 6 GB in memory while the user reads.
- **Columns in `segments`:** a new transcript replaces these rows, so every line would be translated
  again, also the unchanged ones.
- **Translate with the summary model:** the smaller one mistranslated technical terms (ADR-0037).

## Consequences

- The time for a long transcript is not measured yet. ADR-0037 has about 1.3 s per line on an M4 Max,
  with the loading of the model in it. A Mac with 16 GB is slower, so the header shows the progress.
- A sentence that Whisper split into two lines is translated in two parts, without knowing the other.
- An older `mojiroku-mcp` refuses a database with schema v14, as with every new schema version.
