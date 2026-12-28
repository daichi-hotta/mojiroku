# ADR-0083: Split a line where the speaker changes between two sentences

- Date: 2026-12-27
- Status: Accepted
- Related: [#65](https://github.com/daichi-hotta/mojiroku/issues/65), ADR-0009, ADR-0028

## Context

Whisper sometimes writes a question of one person and the answer of another on one line. The app gave the whole
line to one of them. A synthetic dialogue had shown no such line (#129), so lines were not split.

Public recordings of two people on the phone show them. In three Japanese conversations of 10 minutes, 4.3% of
the characters stood under the wrong person, more than half of them in such lines.

## Decision

- **A line becomes several where the speaker changes between two sentences.** Each sentence goes to the person
  who speaks longest in it. That person has to lead by 20% of the time in which there is speech. A turn
  that only touches the line does not count. Without a clear lead the sentence goes to the person who speaks
  longest in the whole line, when that person speaks in at least 20% of it.
- **The time of a sentence is estimated from its length**, because Whisper gives no times inside a line here.
  The letters are spread over the time in which somebody speaks, so a pause in the line does not count.
- **A line is cut only after a mark that surely ends a sentence.** The estimate is too rough for more. A dot after
  an abbreviation and a question in quotation marks do not count.
- **All turns of a person count together.** Before, the longest single turn decided, so a person with several
  short turns in a line lost it to somebody who spoke less.
- **Lines are split only when a transcript is made.** Finding the speakers again keeps the lines, because
  corrections by hand and links refer to the number of a line, and a saved translation to its exact text. It
  does count all turns of a person together.

## Alternatives

- **Times per word from Whisper**: exact cuts, but slower and a change of the decoding for every transcript.
  Not needed for whole sentences.
- **Give a short reply to the shortest turn around it**: right for more replies in the reference text, but
  Whisper does not write replies that were said while somebody else spoke. No line of the real transcripts
  changed.

## Consequences

In the three Japanese conversations 1.5% of the characters are left under the wrong person. Two English
meetings hardly change. The numbers are in [`eval/diarization/README.md`](../../eval/diarization/README.md). The lines
of a saved transcript stay as they are until it is transcribed again. A line without a full stop or a question mark can still hold two
people.
