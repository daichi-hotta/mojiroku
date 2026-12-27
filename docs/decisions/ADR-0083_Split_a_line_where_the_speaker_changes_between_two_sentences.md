# ADR-0083: Split a line where the speaker changes between two sentences

- Date: 2026-12-27
- Status: Accepted
- Related: [#65](https://github.com/daichi-hotta/mojiroku/issues/65), ADR-0009, ADR-0028

## Context

Whisper sometimes writes a question of one person and the answer of another on one line. The app gave the whole
line to one of them. A synthetic dialogue had shown no such line (#129), so lines were not split.

Public recordings of two people on the phone show them. In two Japanese conversations of 10 minutes, 5.3% of
the characters stood under the wrong person, more than half of them in such lines.

## Decision

- **A line becomes several where the speaker changes between two sentences.** Each sentence goes to the person
  who speaks longest in it. That person has to lead by 40% of the length of the sentence. Otherwise the
  sentence goes to the person who speaks longest in the whole line.
- **The time of a sentence is estimated from its length**, because Whisper gives no times inside a line here.
- **A line is never cut inside a sentence.** The estimate is too rough for that.
- **All turns of a person count together.** Before, the longest single turn decided, so a person with several
  short turns in a line lost it to somebody who spoke less.
- **Lines are split only when a transcript is made.** Finding the speakers again keeps the lines, because
  corrections by hand, translations and links to a line refer to its number.

## Alternatives

- **Times per word from Whisper**: exact cuts, but slower and a change of the decoding for every transcript.
  Not needed for whole sentences.
- **Give a short reply to the shortest turn around it**: right for more replies in the reference text, but
  Whisper does not write replies that were said while somebody else spoke. No line of the real transcripts
  changed.

## Consequences

Measured numbers are in [`eval/diarization/README.md`](../../eval/diarization/README.md). Saved transcripts stay
as they are until they are transcribed again. A line without a full stop or a question mark can still hold two
people.
