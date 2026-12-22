# ADR-0061: Transcribe each part of a meeting in the language chosen at that time

- Date: 2026-12-23
- Status: Accepted
- Related: [#197](https://github.com/daichi-hotta/mojiroku/issues/197),
  [ADR-0051](ADR-0051_Offer_only_Japanese_or_English_as_the_transcription_language.md),
  [ADR-0048](ADR-0048_Save_the_live_transcript_next_to_the_final_transcript.md)

## Context

mojiroku transcribes in one fixed language, Japanese or English (ADR-0051). The live captions take
it from Settings when a meeting starts, and the final transcript takes it again at Stop. So a
change during a meeting reached only the final transcript, and there it applied to the whole
meeting. A meeting that starts in Japanese and goes on in English came out wrong in one half,
whatever the user did.

## Decision

- The meeting screen has a Japanese / English switch. It changes the running meeting only. Settings
  keep the language for the next meeting.
- A new transcription language saved in Settings during a meeting counts as the same switch. Saving
  any other setting does not touch the meeting.
- The live captions read the language before every window. The part of the audio that is not final
  yet, at most 14 s, is transcribed again in the new language. Lines that are final stay.
- **The recording keeps the list of switches** in `recordings.language_switches` (schema v13), as
  JSON: `[{"at_ms":0,"language":"ja"},{"at_ms":61200,"language":"en"}]`. The times count from the
  start of the system audio. The column is NULL when nobody switched, and then everything works as
  before.
- The final transcript splits each track at the switches and gives Whisper one language per part.
  For the microphone track the times move by `mic_offset_ms`.
- **A cut moves back to the last pause before the switch, by at most 10 s.** People press the switch
  after they hear the other language, so the sentence that is being spoken belongs to the new
  language. Without a pause in those 10 s, or without the VAD model, the cut is at the switch
  itself.
- When two cuts move to the same pause, the part between them is empty and is left out. A switch
  that the user takes back at once therefore changes nothing.
- **Transcribing the recording again follows the same switches,** also after "Save audio only". The
  audio did not change, so the languages in it did not change either. The language in Settings
  applies only to recordings without switches.
- `Transcript.language` of such a recording is the language that covers most of the audio.

## Alternatives

- **Detect the language of each part:** ADR-0051 removed this from the app, because a wrong guess
  turns whole passages into the other language.
- **Keep the switches in the job only:** the first transcript would be right, but transcribing again
  with a better model would put the whole meeting into one language.
- **Cut at the nearest pause, before or after:** when the pause after is nearer, the sentence that
  made the user press the switch stays in the old language.

## Consequences

- A user who switched too late cannot move the cut afterwards. They can correct the lines by hand
  (Issue #191).
- Each part is a separate Whisper call. No text is lost at a cut, because Whisper gets no decoded
  text from earlier windows anyway (ADR-0032).
- An older `mojiroku-mcp` refuses a database with schema v13, as with every new schema version.
