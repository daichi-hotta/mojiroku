# ADR-0061: Transcribe each part of a meeting in the language chosen at that time

- Date: 2026-12-23
- Status: Accepted
- Amends: [ADR-0051](ADR-0051_Offer_only_Japanese_or_English_as_the_transcription_language.md)
- Related: [#197](https://github.com/daichi-hotta/mojiroku/issues/197),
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
  yet, about the last 14 s, is transcribed again in the new language. Lines that are final stay.
- The live translation follows the rule that holds at the start of a meeting. When the new language
  is also the target, the target moves to the other language. Lines that are final at the switch are
  not translated again, and their translations stay on the screen. The warning that both are the
  same (ADR-0051) compares the target with the current language.
- **The recording keeps the list of switches** in `recordings.language_switches` (schema v13), as
  JSON: `[{"at_ms":0,"language":"ja"},{"at_ms":61200,"language":"en"}]`. The column is NULL when
  nobody switched, and then everything works as before.
- The times count from the first sample of the system audio. When Stop finds no system audio, they
  count from the first sample of the microphone. In the microphone track a switch is at
  `at_ms - mic_offset_ms`, and never before 0. A negative offset therefore moves it later.
- The final transcript splits each track at the switches and gives Whisper one language per part.
  The segment times are moved back to the time of the whole track. The parts of the microphone track
  are joined before `crosstalk::filter_mic_track` runs once over the whole track (ADR-0050).
  A job can be stopped between two parts (ADR-0046).
- The progress stays as it is on each route. A meeting with two tracks shows no percentage. A meeting
  with only the microphone track shows one, and it counts once from 0 to 100 over all parts.
- **A cut moves back to the last pause before the switch.** People press the switch after they hear
  the other language, so the sentence that is being spoken belongs to the new language. A pause is a
  silence of more than 0.4 s, so that the speech ranges of the VAD do not touch after their padding.
- The search covers the 10 s before the switch, but nothing before the previous switch. Of a pause
  that began earlier, only the part inside the search counts. The cut is in the middle of that part.
  So two cuts never cross, and the language between them does not disappear.
- A switch inside a pause cuts at the switch. Without a pause in the search, or without the VAD
  model, the cut is at the switch too. A part without audio is left out.
- Each track finds its own pause, because the sentence in progress can be on one side only.
- Choosing the language that is already in use adds nothing to the list. Going back to the previous
  language within 5 s takes the last switch off the list and adds nothing, so a wrong press does not
  change the final transcript. Each press works on the list that the presses before it left.
- A list with only the start entry is stored as NULL, and the recording then counts as one without
  switches. The entry is stored when its language differs from the start or from Settings at Stop,
  because Settings would then give the whole recording the wrong language. This happens after a
  switch before the first sample, or when a change of Settings is undone in the meeting within 5 s.
- **Transcribing the recording again follows the same switches,** also after "Save audio only". The
  audio did not change, so the languages in it did not change either. This replaces the fresh
  snapshot of ADR-0051 for recordings with switches.
- A recording without switches still takes the language from Settings when it is transcribed again.
  That is how a user repairs a meeting that was recorded with the wrong language. Keeping the first
  language of every meeting would take this away.
- `Transcript.language` of a recording with switches is the language whose parts are the longest in
  total. Each track has its own value, and a meeting takes the one of the microphone, as today.

## Alternatives

- **Detect the language of each part:** ADR-0051 removed this from the app, because a wrong guess
  turns whole passages into the other language.
- **Keep the switches in the job only:** the first transcript would be right, but transcribing again
  with a better model would put the whole meeting into one language.
- **Cut at the nearest pause, before or after:** when the pause after is nearer, the sentence that
  made the user press the switch stays in the old language.

## Consequences

- A user cannot change the languages or the cuts of a meeting with switches afterwards. They can
  correct the lines by hand (Issue #191).
- Each part is a separate Whisper call. A cut in a pause loses no context, because Whisper gets no
  decoded text from earlier windows anyway (ADR-0032). A cut at the switch can fall inside a word.
  That word can then be missing, wrong or written twice.
- An older `mojiroku-mcp` refuses a database with schema v13, as with every new schema version.

## Update: a longer part in the new language (2026-12-24, #472)

Live captions now wait for the permit and keep up to 28 seconds of audio meanwhile, so after a long wait a
switch can transcribe that much again in the new language instead of about 14 seconds
([ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md)).
