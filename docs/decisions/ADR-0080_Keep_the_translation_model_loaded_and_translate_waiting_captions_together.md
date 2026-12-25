# ADR-0080: Keep the translation model loaded and translate waiting captions together

- Date: 2026-12-25
- Status: Proposed, until it is measured on a Mac
- Amends: [ADR-0037](ADR-0037_Optional_local_live_translation.md) (one sidecar per caption, at most four waiting
  captions), [ADR-0038](ADR-0038_Background_model_downloads_and_saved_live_translations.md) (a revised caption
  ended the translation that was running)
- Related: [#542](https://github.com/daichi-hotta/mojiroku/issues/542),
  [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md),
  [ADR-0062](ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md),
  [ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)

## Context

Live translation left most captions without a translation. In a trial on a MacBook Pro (M3, 16 GB), 10 of 64
captions in 106 seconds had one. ADR-0073 had measured 39 and 52 captions without one in three minutes.

For every caption, a new sidecar loaded 5.7 GB, read about 200 tokens of instructions and translated this
one caption. Meanwhile the live captions waited for the GPU. When more than four captions waited, the older ones were
skipped and never translated.

## Decision

- **The sidecar stays while captions come.** `mojiroku-llm --translate-live` loads the model once, reads one
  turn after the other from stdin and writes each translation when it is done.
- **The captions of a turn are translated side by side**, at most six. Each has its own sequence in
  llama.cpp, so it sees no other caption, and its prompt is the one of before. The instructions are read once
  and copied into every sequence.
- **The two words with which an answer may begin are not generated.** The model still decides between `UNCHANGED`
  and `TRANSLATION`: the sidecar compares what it gives to both and reads the longer one together with the prompt.
  This takes the place of the grammar of ADR-0037 here and saves about four steps per caption.
- **A turn takes the captions that wait when it begins**, not those that waited when it was asked for. While
  a turn waits for the GPU, the captions have theirs, and it changes texts and adds new ones.
- **No caption on the screen is skipped.** Final captions come before those that can still change, and new ones
  before old ones. When the translation falls behind, the older ones follow in the next pause. A caption that
  leaves the screen (more than 80 lines) without a translation has none.
- **The permit for heavy work is held for one turn, not for the life of the sidecar.** The live captions get
  the GPU between two turns. This changes the rule of ADR-0037 that the permit is released only after the
  sidecar has ended.
- **All other heavy work ends the sidecar first.** Whoever gets the permit for a transcription, a summary or a
  title calls `live_translation::unload` and goes on when the process is gone. So two models of 6 GB
  are never in memory together. The next turn loads the model again.
- The sidecar also ends when the recording or the translation ends, when the target language changes, and after a
  minute without a caption.
- A caption that changes during its turn no longer ends the sidecar. The turn goes on for the other captions, and
  the old text is dropped.
- Each translation is shown and kept when it is done, not at the end of its turn. So a turn that fails or is
  stopped loses only the captions that were not done.
- One caption that fails is marked, and the others go on. A button lets the user try it again.
- When the sidecar of an earlier turn fails, the turn starts a new one once, because the system can end a process
  that waits. If that one fails too, or no answer comes for 30 seconds, the translation pauses as before, with
  the same button.
- `--translate` is gone. The evaluations use the new mode.

## Alternatives

- **`--translate-lines` for all waiting captions, one run per turn:** the captions would have to wait until the model
  is loaded and all lines are done, one after the other, or the run would have to be stopped and the model loaded
  again.
- **All captions of a turn in one prompt:** it would read less, but one broken answer would lose all of them
  (ADR-0071).
- **The lines before a caption as context (ADR-0071):** it would help with short captions and costs time for
  every caption. Not tried here.
- **A smaller model:** the 4B made mistakes in technical terms (ADR-0037).

## Measured

On Linux with four CPU cores, without a GPU, with 26 lines (13 into English, 13 into Japanese) from the invented
meetings in `eval/summary/meetings` and some short replies:

- 25 translations are the same as before, word for word. The other one says the same in other words. Which other
  captions are in the turn can change the choice between two nearly equal words.
- Six captions took 23 s side by side and 33 s one after the other with the model loaded. Before, three
  captions took 43 s, without loading the model.
- Seven sequences need 480 MB instead of 114 MB for their state.

On a Mac: not measured yet. Open are whether the captions come as early as before, which share of them gets a
translation, and how long a turn takes.

## Consequences

- The model stays in memory while people talk, about 6 GB. Before, it was loaded and freed for every caption, so
  the most memory in use at a time is about the same: 0.4 GB more for the sequences.
- A live caption that becomes ready during a turn waits until the turn ends. Before, it waited for one caption and
  the loading of the model. The measurement on a Mac decides whether six captions in a turn are too many.
