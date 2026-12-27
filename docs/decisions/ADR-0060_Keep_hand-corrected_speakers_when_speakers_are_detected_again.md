# ADR-0060: Keep hand-corrected speakers when speakers are detected again

- Date: 2026-12-22
- Status: Accepted
- Amends: [ADR-0024](ADR-0024_バックグラウンドジョブ基盤.md)
- Amended by: [ADR-0085](ADR-0085_Tell_people_at_one_microphone_apart_in_an_online_meeting.md): the detection
  looks at the microphone's track too, so the rule for `self` below holds for every line that was moved from
  one track to the other

## Context

A user can change the speaker of one line (Issue #19). "Redetect
speakers" writes a new speaker on every line (`replace_speaker_assignments`), so since
v0.7.0 it dropped those corrections without a word.

Issue #332 records each correction in `speaker_corrections`: the line, the speaker the
detection gave, and the speaker the user chose. The text and the line numbers stay the same in a
new detection. Only the speaker ids change, and `S2` may be another person than before. So the
question is which new speaker is the person the user chose.

## Decision

- Every corrected line stays on the person the user chose. `store::correction::carry` does this in
  the transaction of `replace_speaker_assignments`.
- An old speaker and a new one are the same person by the first rule that applies:

  | # | Rule | Limit |
  |---|---|---|
  | 1 | Both are `self` | |
  | 2 | They have the same display name | When several people share it, the closest voice among them decides, or else the first whom no other namesake matched |
  | 3 | The new speaker got most of the old one's lines, and most of its lines came from the old one | The new one has no name. A tie does not count |
  | 4 | Their voiceprints are the closest pair among the people whom rules 1 to 3 did not match, with a cosine of at least 0.5 (`CARRY_DISPLAY_NAME_MIN_COS`) | The new one has no name |

  Corrected lines do not count in rule 3, because the detection had them wrong.
- When rule 3 or 4 finds a person whom the user had chosen for a line and had named, the new
  speaker gets that name. For everybody else the names follow the voice, as before (ADR-0024).
- **When no rule applies, the person stays as a speaker made by hand** (`speakers.manual = 1`), with
  the same name and the next free number. All lines on that person share this speaker. This also
  covers two people whom the new detection made one: the one with more lines is the new speaker, and
  the other one stays by hand.
- A line set to "no speaker" stays without one.
- The rows get the new ids. `predicted` becomes what the new detection says, and `corrected_at` does
  not change. The detection never looks at the microphone track, so for a line moved to or from
  `self` it keeps the old `predicted` person, or NULL when that person is not found again.
- When the new detection agrees with the user, the row stays with the same speaker in both columns,
  so that the next detection keeps the line too.
- Nobody can change the speaker of a line while a transcription or a detection of the recording
  waits or runs (`error.segment.busy`, as for the text of a line). The job reads the lines when it
  starts, so it would undo such a change.
- `replace_transcript` still drops the rows, because the line numbers then point at other text.

## Alternatives

- **Ask before a new detection, and drop the corrections:** the user would have to choose between
  their corrections and a better detection.
- **Leave a line without a speaker when the person is not found** (an earlier version, PR #134):
  the user's choice is lost, and a notice about it is gone after a restart.
- **Match by voice only:** a person made by hand has no voiceprint, and one with a few short lines
  has a poor one.

## Consequences

- A new detection can leave a speaker made by hand next to a detected speaker who is the same person.
  The user can then move the lines with the usual menu.
- Corrections from before schema v11 were not recorded, so a new detection still drops them.
- The rules are tested with made-up speakers and voiceprints, not on a real recording.
- Code that rewrites `segments` must decide what happens to `speaker_corrections`.
