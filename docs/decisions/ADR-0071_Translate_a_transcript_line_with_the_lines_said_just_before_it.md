# ADR-0071: Translate a transcript line with the lines said just before it

- Date: 2026-12-24
- Status: Accepted
- Amends: [ADR-0043](ADR-0043_Block_simplified_Chinese_characters_in_Japanese_output.md),
  [ADR-0062](ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md)
- Related: [#40](https://github.com/daichi-hotta/mojiroku/issues/40)

## Context

ADR-0062 translates each line of a saved transcript alone. Japanese often leaves out who does something
and what is meant, so a line alone can have several translations. The model then picks one, and some
of them are wrong. 「それは私から聞いておきます」 (I will ask them) became "I'll find out from her", and an
agreement such as "Okay, chat goes only on the contact page" started with 「いいえ」.

ADR-0069 makes this more common, because most lines are now a single sentence.

## Decision

- **A line goes to the model together with up to three lines before it**, in their original language and
  in their own block of the prompt. The model is told to read them and to translate the caption alone.
- The three lines have at most 1024 bytes together, and the ones nearest to the caption win. If a long
  caption does not fit into the 2048 tokens with them, it is translated without them.
- **A text that the transcript has more than once is translated without them.** Its translation is
  stored once and shown under each of these lines (ADR-0062), so it must not depend on what was said
  before the first one. When a correction makes a text a repeated one, its translation is deleted, and
  the next run makes it alone. A new transcript deletes the translations of all its repeated texts,
  because the table does not say which of them were made alone.
- Correcting a line does not translate the lines after it again, although it was part of their context.
- Live translation (ADR-0037) still translates a caption alone. Without lines before the caption, the
  prompt is the same as before.
- **Translations into Japanese use the filter of ADR-0043**, also the live ones. The 9B wrote
  「なぜ这么快だった」 for "why the second page load was so quick", in one of 53 lines. ADR-0043 had left
  translations out. The filter reads the whole vocabulary at every start of the sidecar, so a live caption
  takes about 0.1 seconds longer. ADR-0037 measured 1.3 seconds for one.

## Alternatives

- **The lines before it with their translations, as earlier turns of a chat:** the words would stay the
  same over a whole meeting, but a wrong translation would be copied into the next lines, and a run that
  goes on after a stop would have to load them first.
- **Several lines in one request:** the model would have to return them one by one in a fixed format, and
  one broken answer would lose all of them. Each finished line could not appear at once either.
- **The lines after it as well:** they would help with an unfinished sentence. Not tried.

## Consequences

- Measured with the 9B on invented meetings (`eval/summary/README.md`): 53 of 69 translations changed,
  and most of these fit the meeting better. Seven lines have a wrong meaning in one of the versions. Three
  of them are right now, one can be read both ways, one is still wrong, one has another mistake than
  before, and one is wrong only now: "Who tells the customers?" became 「誰に顧客に伝えるのですか」.
- Nothing from the earlier lines appeared in a translation, also not in 14 lines written to provoke it.
- The longer prompt takes time. Five lines took 20 instead of 14 seconds each on a CPU with four cores.
  On a Mac, where the GPU reads the prompt, this is not measured.
- A meeting translated by an older version keeps its translations. Only lines without one are translated.
