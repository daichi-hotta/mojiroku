# ADR-0058: Name speakers automatically when the voice clearly matches the speaker library

- Date: 2026-12-21
- Status: Accepted
- Related: [#227](https://github.com/daichi-hotta/mojiroku/issues/227), [#228](https://github.com/daichi-hotta/mojiroku/issues/228),
  ADR-0018 (speaker library voiceprint matching). Supersedes ADR-0018's "never auto-confirm" for clear matches.

## Context

ADR-0018 built the speaker library as suggestion-first: `identify_speakers` returns the closest
person with a cosine score and a margin to the runner-up, and the user confirms every match.
In practice the user names the same colleagues in every meeting by hand. The revised UI
(#228) wants a new recording to show a known person's name without a click, while keeping
a wrong name easy to undo.

ADR-0018 measured TitaNet-large centroids of well-aggregated speech (about 50–220 s per person):

| Pair | Cosine |
|---|---|
| Same person, across recordings | 0.926 |
| Different people, across recordings (max) | 0.318 |
| Different people, within one recording (max) | 0.611 |
| Different people, cross-check in the other direction | ≤ 0.40 |

The 0.611 case came from a short speaker (about 35 s) whose centroid drifted. ADR-0018 also
found that short speech makes even the same person drop as low as 0.27 on split halves.
That is why speakers under the enrol gate (`MIN_ENROLL_MS` = 20 s) are not matched.

## Decision

- After a transcription job with speaker separation, and after a speaker-separation redo,
  the job calls `SqliteStore::auto_name_speakers`. It links a speaker to a library person and
  sets that person's name as the display name, in one transaction, only when all hold:
  - cosine ≥ **τ = 0.75** (`AUTO_NAME_MIN_COSINE`) and margin to the runner-up ≥ **0.15**
    (`AUTO_NAME_MIN_MARGIN`). With one person in the library there is no runner-up, and only τ applies.
  - the speaker is above the enrol gate, is not linked yet, and has no display name or
    already has that person's own name. A redo carries display names forward but drops
    library links (ADR-0018), so an automatically named speaker comes back with the name and
    no link; linking it again keeps the voice in the person's voiceprint and keeps the undo.
  - the speaker is not the meeting's own mic speaker (`self`).
  - the person is not already linked to another speaker of the recording, and no other
    speaker of the recording also clears the bar for that person. One person is one voice:
    when two speakers match the same person, one match is wrong and the voiceprints cannot
    say which, so neither is named.
- Why τ = 0.75: it sits above the highest different-person value seen (0.611, a short and
  drifted speaker) with room to spare, and below the same-person value (0.926). The margin
  of 0.15 refuses cases where two people are both close. A wrong name is worse than no name
  (it teaches the library a wrong voice once the user keeps it), so the bar favours misses.
- The values are provisional, as ADR-0018 said: the cross-recording same-person data is n=1
  on one Mac. They are constants in core so they can be tuned from real use.
- Undo: in the speaker chip's name popover, a speaker whose name equals the linked person's
  name shows “Not this person” instead of “Unlink”. It unlinks the speaker, clears the name, and
  saves a row in `speaker_rejections` (schema v10) keyed by recording and person. Auto-naming
  never picks a rejected person in that recording again, so a redo or re-transcribe does not
  undo the undo. The key leaves out the speaker id because a redo renumbers speakers; the cost
  is that the rejected person is not named automatically anywhere in that recording, which fits
  the rule that a miss is better than a wrong name. The user can still pick the person by hand.
- A re-transcribe (`replace_transcript`) drops the recording's library links and voiceprints
  except the meeting's own mic speaker (a speaker-separation redo already dropped the links):
  new speaker ids belong to other voices, so a stale link would point at the wrong person and
  block auto-naming, and a stale voiceprint would be matched as if it were the new voice.
- Auto-naming inserts a link only where the speaker still has none when its transaction runs,
  so a person the user picks while a job finishes is never replaced.
- Setting: Settings › General › Recording “Name speakers automatically”, default ON
  (`Settings.auto_name_speakers`). Like every job option it is captured into `jobs.params`
  (`JobParams.auto_name`) at enqueue time. Jobs queued by older versions carry `false`.
- Auto-naming is best effort. A failure is logged and the transcript stays saved.

## Consequences

- A known colleague's name appears on new recordings without a click.
- Automatic links are added to the person's voiceprint average, like a hand-made link. A wrong
  automatic link that the user does not undo makes later matches for that person worse. The
  high bar and the one-person rule keep this rare; “Not this person” removes it.
- Speakers with less than 20 s of speech are never named automatically.
- If real use shows misses or wrong names, change the two constants and record the data here.

## Note (2026-12-27): the list of participants

When a recording has a list of participants (#489), a voice without a name is named only if the
matched person is on it (#545), so nobody who was not there is named automatically. Names are
compared without regard to width, case, invisible characters and spaces, because 「佐藤 花子」 and
「佐藤花子」 are one person. The user counts as being on every list: the guests of a calendar event
do not include them. The user is whoever the voice of the own microphone is named after in this
recording, or else in the latest recording that has such a name. Without one, their voice stays a
suggestion too. A match that is
not on the list stays a suggestion, and the runner-up is not taken instead. A voice that already
carries the matched person's name is linked again even when that person is not on the list.
Without a list nothing changes.
