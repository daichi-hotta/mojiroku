# ADR-0095: Remove a passage by silencing it

- Date: 2026-12-29
- Status: Accepted
- Related: [ADR-0077](ADR-0077_Add_words_to_the_final_transcript_that_only_the_live_captions_have.md), [ADR-0090](ADR-0090_Keep_the_tracks_of_a_meeting_as_FLAC.md), [ADR-0091](ADR-0091_Record_silence_during_a_pause.md), [ADR-0094](ADR-0094_Copy_the_history_to_a_folder_and_bring_back_only_what_is_missing.md)

## Context

A recording often holds something that should not be kept: small talk before a meeting, a phone number, words that
somebody asked to have deleted. Until now only the whole recording or all of its audio could go.

## Decision

- **The passage becomes silence, and nothing moves.** Lines, captions, topics and notes hold times. Cutting the audio
  would mean moving all of them, and one that is forgotten would play the wrong place.
- **All files of the recording are silenced**, each in its own time, because the tracks can begin at different moments.
  A WAV file is written in place. A FLAC file is written anew and takes the place of the old one.
- **The user chooses lines, not times.** The passage reaches to the end of the line before and to the start of the line
  after, because words that were not understood may be in between. Without a line after, it reaches to the end of the
  audio, which can be later than the saved length. Lines that overlap go too: two people who talk at
  once have one sound in the file for playback.
- **What says the words goes with them:** the lines, their translations and those of the next three lines, which were
  made with the lines before them (ADR-0071), live captions of that time and those without a
  time, and people who spoke only then with their voiceprints, also when the user gave their lines to somebody else.
  A voiceprint stays only while a line is left that was heard as that person. The person stays in the list while a
  line is theirs or can be given back to them. Somebody who was heard but got no line goes too, because nothing says
  when that was. Answers to questions about the recording can quote it, so they go, and a question that is being
  answered is cancelled. The question before the removal says so when live captions go because they have no times.
- **The database file is tidied up at once.** SQLite overwrites deleted words (`secure_delete`), the search index is
  merged, `VACUUM` drops what older versions freed without overwriting it, and the log is emptied. While another program
  reads the database, the log waits until the app starts again. `tidy_up_owed` (schema v21) remembers a tidy-up that
  could not end, for example because the disk was full, and the next start does it. A correction of the minutes by hand
  leaves its tidy-up to the next start, or every correction would take seconds in a large history.
- **The minutes, the title and the note stay**, and the minutes are marked out of date. Only the user can tell what in
  them comes from the passage. The question before the removal says so. Older versions of the minutes, which no screen
  shows, go at once. Minutes from before the removal (`summaries.before_removal`, schema v21) go when they are made
  again or corrected by hand, so there is no undo for that step.
- **It cannot be undone.** A copy for an undo would keep what the user wants gone.
- **The audio goes first, then the lines.** If the app ends in between, the lines are still there, and doing it again
  finishes the work. The message says when only the lines, or a part of the audio, are left to do.
- **Without audio only the lines go.** A user who deleted the audio before can still remove what was said.
- **A copy that is being made is checked.** Each file has a count of how often it was silenced, which a
  track keeps when it becomes a FLAC file. The FLAC copy of a track
  and a backup compare it and do their work again. A backup also copies the database again when a passage was removed
  meanwhile. A title that is being made is dropped when lines went, and minutes do not begin with lines that are gone.

## Alternatives

- Cutting the audio: see above. The time saved on the disk is small, because silence takes almost no space in FLAC.
- Choosing times in the player: more exact, but slow, and the user would have to find the lines anyway.
- Removing sentences from the minutes with an AI: it would miss some, and nobody would notice.

## Consequences

- The length of the recording stays, and the player is silent for that time.
- Exported files and older backups still have the passage. The question says so.
- An imported file that is stored as MP3 or M4A cannot be changed in part. The menu says why.
- Blocks of a solid-state disk can keep old samples until the disk reuses them, as with every deleted file.
