# ADR-0068: Transcribe a part again that lost a sentence

- Date: 2026-12-24
- Status: Accepted (a safety net since [ADR-0069](ADR-0069_Ask_Whisper_for_punctuation_in_Japanese_recordings_and_keep_it_from_skipping_speech.md), which keeps Whisper from skipping the sentences)
- Related: [Issue #448](https://github.com/daichi-hotta/mojiroku/issues/448), [ADR-0031](ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md)

## Context

Whisper transcribes a long recording in audio windows of up to 30 seconds. Now and then it leaves out the
first sentences of a window and starts with a later one. In most cases the segment of that later
sentence lasts as long as all of them, so nothing in the transcript shows that something is missing. In
one case the lost time had no segment at all.

In 16 joined FLEURS recordings with 320 Japanese sentences, 7 sentences were lost this way, up to 26
seconds in a row. Repeating the same audio on its own brought back every one of them. In 15 recordings with
300 English sentences none was lost.

## Decision

- After a file or a finished recording is transcribed, look for parts with much speech and little text.
  A part is a segment, or the time between two segments. The recording itself gives the usual
  number of letters per second of speech. A part lost a sentence when more than 5 seconds of
  its speech have no letters at that rate (`LOST_SENTENCE`).
- Only time in which the voice detection found speech counts. With the pauses included, some normal
  segments came close to one that had lost a sentence. When the voice detection did not run,
  nothing is repeated, because Whisper makes up text for silence (ADR-0031).
- Transcribe the audio of such a part again on its own. Use the new text when it has at least half of the
  letters that were missing. Otherwise the first text stays, also when the second call fails. Two
  tries at the same words differ by a few letters, and for laughter or music Whisper makes up a
  short phrase. Neither may replace the first text, and nor may a text that repeats itself.
- Since [ADR-0077](ADR-0077_Add_words_to_the_final_transcript_that_only_the_live_captions_have.md) a segment that
  repeats itself is transcribed again too, and the new text is used unless it also repeats itself or is too
  short for its speech.
- Live captions and dictation do not do this. Somebody waits for them, and a finished recording
  is transcribed again anyway.

## Alternatives

- **A fixed number of letters per second:** slow and fast speakers differ by more than a lost
  sentence changes.
- **Beam search for every window:** costs time on every recording for an error in few of them.
- **Audio windows that overlap:** every recording takes longer, and the text of the shared part has
  to be matched.

## Consequences

- With the fix none of the 320 Japanese sentences was lost, and the character error rate fell from 7.8% to 5.6%.
- A repeat costs one more audio window. In both languages together seven repeats gained nothing, next to at least
  207 normal windows. The English text stayed the same.
- Six clips played backwards, between normal ones, stood in for sound that passes for speech. They led to four
  repeats, and none of them brought in new text.
- A lost sentence of less than about 5 seconds is not found.
- The numbers come from joined clips of read sentences ([eval/stt/README.md](../../eval/stt/README.md#lost-sentences)).
  How often it happens in a real meeting is not measured.
