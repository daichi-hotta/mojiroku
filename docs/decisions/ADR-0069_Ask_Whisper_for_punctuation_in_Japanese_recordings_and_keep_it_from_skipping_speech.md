# ADR-0069: Ask Whisper for punctuation in Japanese recordings and keep it from skipping speech

- Date: 2026-12-24
- Status: Accepted
- Amends: [ADR-0059](ADR-0059_Give_Whisper_a_list_of_terms_before_every_audio_window.md), [ADR-0068](ADR-0068_Transcribe_a_part_again_that_lost_a_sentence.md)
- Related: [ADR-0008](ADR-0008_VADはwhisper内蔵Sileroを独立適用.md), [ADR-0065](ADR-0065_Dictate_into_other_apps_without_a_language_model.md)

## Context

Many Japanese recordings came back without a single full stop. In 16 joined FLEURS recordings with 320
sentences Whisper wrote 156 of 380 full stops and 262 of 555 commas. Some recordings had nearly all of
them and others none. English recordings had all of them.

Without full stops a line of the transcript ends where the speaker takes a breath. One sentence was spread
over two or three lines.

Whisper continues in the style of the text before the audio. For a dictation, 「次の文章には、句読点を付けます。」
("The next text gets punctuation.") already stands there (ADR-0065). With the same sentence before every
window of a recording the full stops came, but 3 of the 320 sentences were lost, although ADR-0068
transcribes such parts again. The tokens of every window showed two reasons, and both are older than this
sentence:

- **Whisper ends a window early.** It writes one sentence and its end time, and then stops. whisper.cpp takes that
  for silence up to the end of the window, as OpenAI's code does, and moves on by the full 30 seconds. 23
  seconds of speech were skipped that way.
- **Whisper jumps ahead.** After the end time of one sentence it sets the start time of the next one several seconds
  later, and leaves out what was said in between.

Neither can be right here, because the voice detection cuts the silence out before Whisper gets the audio
(ADR-0008).

## Decision

- **Put 「次の文章には、句読点を付けます。」 before every audio window of a Japanese file or finished recording.**
  It follows the user's terms, because the end of the text has the most influence, and counts towards the
  223 tokens of ADR-0059.
- **English recordings do not get a sentence.** They come with punctuation anyway.
- **Live captions do not get one.** Their audio ends in the middle of a sentence, and after a finished
  sentence Whisper made up the rest (ADR-0059).
- **After an early end, go on from the last time,** or one second after the start of the window if that is
  later. Without that step, noise could cost a window for every short sound. Only when less than a second of the
  audio is left, it counts as finished. In the measured recordings at most 0.6 seconds were left after the last word.
- **The next segment starts at most 2 seconds after the last one ended.** Normal pauses between two joined
  sentences took up to 1.5 seconds in the audio that Whisper gets.
- The last two are changes in the vendored `whisper.cpp`, because there is no setting for them. They hold for
  live captions and dictation too.
- **A short recording that went wrong is transcribed again without the sentence,** as a dictation is
  (ADR-0065): when Whisper wrote the sentence itself, far too little text, or the same words twice. With less than
  60 seconds of speech nothing else shows how much text to expect. In a longer recording only the line that looks
  like the sentence (the rule is in ADR-0065) is transcribed again without it, if it has at least a second of
  speech. The line stays if the new text has less than what stood beside the sentence. Nothing is dropped,
  because somebody may really have said such words: then they come again (added 2026-12-28, after a dictation of two minutes came with
  「次の文章は、読点を付けます。」 in place of two sentences).
- **A short recording with fewer than 4.5 letters for a second of speech is transcribed again too.** One sentence
  of two can be missing there, and ADR-0068 cannot see that without other lines to compare. The text without
  the sentence wins only if it has a fifth more letters. Of 135 short recordings 17 are read more slowly than that and
  cost a second run. With one sentence left out, 128 of 129 are below the limit.
- **Without the voice detection a recording does not get the sentence.** Both changes to whisper.cpp count on audio
  without silence, and all the numbers below were measured that way.

## Alternatives

Other texts were tried on the first 100 seconds of two recordings, with 17 full stops and 25 commas in the
reference:

| Text before the audio | Full stops | Commas | Error rates |
|---|---:|---:|---|
| None | 0 | 9 | 2.6%, 1.8% |
| 「。」 | 11 | 15 | 7.4%, 4.3% |
| 「はい。」 | 16 | 17 | 5.0%, 6.8% |
| 「こんにちは。今日は、よろしくお願いします。」 | 16 | 21 | 2.6%, 4.7% |
| 「次の文章には、句読点を付けます。」 | 16 | 26 | 2.6%, 3.2% |

- **The greeting** also starts many real meetings, so an echo of it could not be told from speech.
- **Let the summary model add the punctuation:** it takes minutes for a long recording and can change words.
- **Only repeat the parts that lost a sentence (ADR-0068):** the repeat can lose the same sentence again. It stays
  as a safety net.

## Consequences

- The 16 Japanese recordings now have 384 full stops for the 380 of the reference, and 682 commas for 555. The
  character error rate, which does not count punctuation, went from 5.6% to 5.5%. No sentence was lost,
  and the repeats of ADR-0068 were not needed.
- Most lines are now one sentence: 332 of 379 lines have one full stop, at the end. Before, it was 140 of 564.
- Sound that passes for speech gets text more often, because Whisper can no longer skip it. Three clips played
  backwards, between normal ones, all came back as senseless syllables. Before, one of them did. In a
  transcript such a line can be seen and played again, and a missing one cannot.
- A whisper.cpp update must keep both changes. `scripts/ci/check-pitfalls.sh` fails without them.
- When the voice detection did not run, both changes still act, because whisper-rs has no way to turn them off for
  one transcription. A segment after a long silence can then get a start time that is too early, and Whisper gets to
  hear silence that it skipped before, for which it can write a stock phrase (ADR-0031). The app downloads the voice
  detection before it transcribes a file, so this takes a failed download or a broken model.
- The numbers come from joined clips of read sentences ([eval/stt/README.md](../../eval/stt/README.md#punctuation)).
  Free speech in a real meeting is not measured.
