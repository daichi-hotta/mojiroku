# ADR-0084: Do not move other lines when one speaker is corrected

- Date: 2026-12-27
- Status: Accepted
- Related: [ADR-0060](ADR-0060_Keep_hand-corrected_speakers_when_speakers_are_detected_again.md),
  [ADR-0070](ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md)

## Context

Issue #19 wanted one correction to fix more than one line: when the user gives a line to another
person, the app should also move the other lines in which that person speaks. The condition was that
this does not add more mistakes than it removes.

We tried it with a voiceprint (TitaNet) for every line of six public recordings: three Japanese phone
conversations and three English meetings, 1,893 lines of at least a second. Nemotron gave 146 of them
to the wrong person. Each wrong line of a person with other lines was corrected once, 145 corrections
in all, and a rule then moved other lines from the old person to the new one.

| Rule for the lines that move too | Mistakes fixed | Right lines broken |
|---|---:|---:|
| The voice is closer to the new person | 195 | 642 |
| The voice is much closer to the new person (0.2) | 60 | 117 |
| The line sounds more like the corrected line than like the old person | 70 | 213 |
| The next line, when it has the same old person | 7 | 53 |

Every rule breaks more than it fixes. Moving lines by voice without any correction fails in the same
way. In 137 of the 146 wrong lines somebody else speaks at the same time for more than half of the line
(316 of the 1,747 right ones), so the voiceprint of such a line holds two voices.

## Decision

- **A correction changes the line that the user corrected, and no other line.**
- The app keeps one voiceprint per speaker, not one per line.

## Alternatives

- **Offer it as a button with an undo:** the user would have to check every moved line, and most of the
  moves are wrong.
- **Offer it only when the user makes a new person:** this case works. When the detection has put two
  people under one name, dividing the lines by voice into two groups found 74% of the lines of the
  missing person, and 85% of the moved lines were right (150 trials with one person taken out).
  Nemotron found too few people in none of the 11 recordings of ADR-0070, so few users would see the
  button. It is worth building when such recordings turn up.

## Consequences

- A user with many wrong lines corrects each of them or starts the detection again (ADR-0060).
- The method is in [eval/diarization/README.md](../../eval/diarization/README.md). Measure again when
  the model for voiceprints or for the speakers changes.
