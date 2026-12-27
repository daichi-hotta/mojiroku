# ADR-0085: Tell people at one microphone apart in an online meeting

- Date: 2026-12-27
- Status: Accepted
- Related: [#561](https://github.com/daichi-hotta/mojiroku/issues/561),
  [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md),
  [ADR-0050](ADR-0050_Drop_meeting_mic_segments_that_are_leaked_remote_audio.md),
  [ADR-0070](ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md)

## Context

When two or more people join an online meeting at one Mac, the microphone hears all of them. ADR-0017 gave the
whole track to the user, so the words and the to-dos of a colleague in the room stood under "You".

Nemotron can tell the voices of the microphone's track apart. We measured whether it also finds people who are
not there, on public conversations (IngCrowd japanese-themed-dialogue 01 to 04, AMI EN2002a and EN2002b):

| Microphone | Recordings | Voices found |
|---|---:|---|
| One person with headphones, 5 to 13 minutes | 14 | One. Twice also a voice of at most 3 seconds |
| One person, and the others from the loudspeakers | 6 | One, and those of the others |
| Two to four people in the room, made from headset tracks | 6 | Everybody, for 13 seconds or more each |

The voices from the loudspeakers are easy to recognize. The microphone is quieter than the system track in 68
to 89% of their time, and in 8 to 12% of the user's.

## Decision

- **The microphone's track goes through Nemotron too**, after the filter for leaks (ADR-0050).
- **A voice counts as a person in the room** when it talks for at least 10 seconds in all, and when the
  microphone is quieter than the system track in at most 40% of that time.
- **The loudest of them is the user**, who usually sits in front of the Mac. The others get the numbers after
  the people on the other side, and the label 「同席者3」 or "In-room 3".
- **With one such voice nothing changes.** The whole track is the user's.
- **The label tells the track of a line** when the speakers are found again. A line of the user or of somebody
  in the room comes from the microphone, so a meeting from before this change gets its people in the room too.
- **It is best effort.** With the other engine (pyannote), or when the model fails, the user keeps the track.

## Alternatives

- **pyannote for the microphone**: it often finds more people than there are in a long recording (ADR-0070), and
  here that would hurt everybody who is alone.
- **The person who talks most is the user**: wrong for everybody who listens more than a colleague does. The
  loudness has a reason in the room.
- **Store the track of each line**: exact, but a change of the database for a rare case. The label is enough.

## Consequences

- Making a transcript takes longer by one more run of Nemotron, 11 seconds for 5 minutes of audio on 4 CPU cores
  without a GPU.
- When a colleague sits closer to the Mac, "You" and "In-room" are the wrong way round, and giving both of them
  names repairs it.
- A colleague who talks for less than 10 seconds stays under "You".
- The live captions still show one person for the microphone.
- Nobody tried it with a real room and a real Mac yet. The test rooms are headset tracks mixed together.
