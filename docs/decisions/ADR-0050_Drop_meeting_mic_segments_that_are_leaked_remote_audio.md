# ADR-0050: Drop meeting mic segments that are leaked remote audio

- Date: 2026-10-29
- Status: Accepted
- Related: ADR-0017 (meeting system-audio capture), ADR-0031 (VAD gaps and silent input),
  ADR-0035 (VAD level adjustment), `eval/stt/reference.py`

## Context

A meeting is recorded as two tracks: the microphone (the owner, `self`) and the system
audio (everyone else). Each is transcribed on its own and merged by time (ADR-0017). When
the owner uses speakers instead of headphones, the microphone also hears the other
participants, far more quietly than the owner's own voice. Silero VAD rightly keeps that
audio, because it is speech. Whisper then decodes the faint copy into degraded text, or
into a stock phrase such as 「ご視聴ありがとうございました」, and the merged transcript shows
it as the owner's words next to the clean system-track text of the same moment.

This was found by comparing a private two-track meeting with the meeting tool's own
automatic transcript, using `eval/stt/reference.py`. That script aligns the two locally
and prints only aggregate numbers. The meeting content, names and length stay private;
only counts and levels are recorded here. The reference is another automatic transcript,
so differences are disagreements, not proven errors. Leaked segments are the exception:
the levels below identify them without relying on the reference's wording.

Within the time span both transcripts cover:

| Mic segments | Count | Mic level (median dBFS) | System level at the same time |
| --- | ---: | ---: | ---: |
| Supported by the reference | 115 | −23.7 | −89.7 (silent) |
| Stock hallucination phrase, not in the reference | 6 | −50.1 | −24.7 |
| Other text not in the reference | 29 | −45.9 | −25.9 |

All 35 unsupported mic segments occurred while the system track had speech, and only 5
resembled the system-track text closely enough to be caught as a plain duplicate. They
sit about 25 dB below the owner's voice and below the system track: leaked remote audio,
not the owner speaking.

## Decision

After both tracks are transcribed and before they are merged
(`transcribe_meeting_dual_track_with_options`), `crosstalk::filter_mic_track`:

1. Decodes each track again into a 100 ms energy envelope, one track's PCM at a time, and
   checks for Stop before each decode (ADR-0046).
2. Measures each mic segment on the mic track and on the system track at the same moment.
   A segment's level is its loudest 300 ms: a Whisper segment can span a VAD gap, and a
   mean over the pause would make a short reply look as quiet as a leak. Mic time `t` is
   system time `t + mic_offset_ms`, the convention of `merge_tracks`.
3. Learns the owner's level as the median mic level of mic segments that are at least
   20 dB louder than the system track. With fewer than three such segments, nothing is
   dropped.
4. Drops a mic segment when the system track is active (above −45 dBFS), the mic is
   quieter than the system track, **and** the mic is at least 10 dB below the owner's
   level. A reply spoken over someone else stays, because it is loud on the mic.

It is best effort: if a track cannot be decoded again, the mic transcript is unchanged. It
prints one diagnostic line (own level, dropped / total). Live captions, single-track
recordings and re-running speaker separation (which does not re-transcribe) are unchanged.

### Thresholds

On the same meeting, simulated over the saved transcript:

| Own-voice margin | Mic vs system | Dropped: phrase / other unsupported / supported | CER vs reference |
| --- | --- | --- | ---: |
| (no filter) | | 0 / 0 / 0 | 21.2% |
| 6 dB | below | 6 / 23 / 3 | 18.6% |
| **10 dB** | **below** | **6 / 19 / 1** | **18.9%** |
| 15 dB | below | 6 / 19 / 1 | 18.9% |
| 10 dB | 6 dB below | 6 / 18 / 1 | 18.9% |
| 10 dB | 6 dB above | 6 / 19 / 1 | 18.9% |

The result barely depends on the mic-versus-system margin; the own-voice margin decides it.
10 dB drops every stock phrase and two thirds of the other unsupported text while keeping
114 of 115 supported segments. 6 dB scores slightly better here but drops three supported
segments, so the safer value was chosen.

### Check on the real pipeline

`meeting_cli` runs this Rust filter on the same meeting's saved audio: both tracks, then
the product merge, with no speaker separation. It ran on an Apple Silicon Mac with Metal,
automatic language and greedy decoding. Each row is one Whisper run, scored without and
with the filter:

| Model | Without filter | With filter | Without fillers | Mic segments dropped | Stock phrases |
| --- | ---: | ---: | ---: | ---: | ---: |
| turbo | 21.2% | **19.2%** | 18.7% → 16.6% | 56 | 11 → 0 |
| full large-v3 | 22.9% | **20.5%** | 20.8% → 18.3% | 48 | 10 → 0 |

The last two columns count the whole recording, including the part the reference does
not cover. Character errors fell by 212 (turbo) and 257 (full). The cost shows on turbo:
reference text with no mojiroku text at all rose from 188 to 233 characters, and mic-side
reference cues with no mojiroku segment from 1 to 8. A few quiet real remarks are dropped
with the leak.

The app's own saved transcript of this meeting (full model) scored 21.2% without the
filter, while a fresh full-model run scored 22.9%. Differences of a point or two between
runs and models are within run-to-run variation, so this meeting does not decide turbo
versus full (ADR-0034).

## Alternatives considered

- **A blocklist of stock phrases.** It removes 「ご視聴ありがとうございました」 but not the
  degraded duplicates (29 of 35 segments here), and it could delete a phrase that was
  really said.
- **Acoustic echo cancellation at capture.** It would change the recording itself and the
  capture path on every Mac; much larger than this problem needs.
- **Gating the mic PCM before Whisper.** It changes Whisper's windows and needs a frame
  decision; the measurement was per segment, and a segment decision is simple to test.
- **Lower VAD sensitivity.** The leaked audio is speech, so VAD is right to keep it.

## Update: live captions (2026-12-24, #472)

Live captions follow this rule too since [ADR-0073](ADR-0073_Transcribe_each_track_of_a_meeting_on_its_own_while_recording.md),
with two differences. For the final transcript see the next updates, which do not apply to live captions.

- A recording has no three own-voice lines at its start, and a final line on the screen is not taken
  back. Until then, a part that rises and falls with the system track and is 10 dB quieter is dropped.
- A leaked part is silenced before Whisper. The reason against it was the change of Whisper's windows. Live
  captions have short windows that change all the time, and leaving the leak in costs a run of Whisper and
  can end in a stock phrase.

## Update: words of the live captions (2026-12-25, #474)

[ADR-0077](ADR-0077_Add_words_to_the_final_transcript_that_only_the_live_captions_have.md) adds words of the live
captions to the final transcript. When fewer than three segments hold only the owner's voice, three captions
that do tell the owner's level instead, and segments are dropped with it. Nothing is dropped only when
neither tells it. A caption that this rule would drop adds no words.

## Update: a word of the owner in a sentence of the others (2026-12-27, #557)

The loudest 300 ms of a segment is right for a short reply next to a pause. It also kept a whole sentence of
the others in which the owner said 「はい」. The rule above now decides about the whole segment first, but
no longer drops one in which the owner talks for 1.2 seconds or more: softly, for example, before the others
begin. In a segment that stays, each sentence goes away when all of this is true:

- The others reach the microphone at all. With headphones it is as quiet while they talk as in a pause, so
  no sentence is judged. With loudspeakers its level then rises by at least 10 dB. This is looked at from
  2 minutes before the segment to 2 minutes after it, because people change to headphones or to another room
  during a meeting. The noise level from these minutes also decides which moments count as a leak.
- The owner is loud in at most 30% of the time in which the sentence has the owner's or a leaked voice.
- The leak lasts at least a second of it. The times of a sentence are estimates (ADR-0083).
- The segment is at most 30 seconds long. Whisper hears 30 seconds at a time, so a longer one spans a pause.
- The owner never says 1.2 seconds or more in the whole segment, counted with pauses of at most one second. That
  is more than a 「はい」. The times of the sentences are estimates, so nobody can tell which sentence it belongs
  to, and Whisper often writes a question and its answer as one. The others can say 「うん」 in such a pause.
- The live captions added no words to its segment. They can join an answer to a sentence of the others with 「、」.
- It has no mark in the middle, such as 「？」, 「…」, a dash or the dot in "3 p.m.". In Japanese a space counts too,
  because Whisper often writes one instead of 「。」. The text after it can be a quotation or the answer. Commas,
  quotation marks, brackets, "2.5", "3〜4", "follow-up", "Dr. Smith" and "No. 3" do not count.
- The owner had no time to say it. Their time is that of all their phrases in the segment and 0.5 seconds more,
  because words begin and end softly and people say 「ありがとうございます」 quickly. A sentence needs a second
  for 10 letters or digits, or for 20 letters of the Latin alphabet, a little faster than people talk. The
  estimates can put the owner's voice into the sentence next to theirs, so every sentence stays that they had
  the time to say. A sentence of the others that stays is the smaller harm.

A sentence that stays although the owner is silent at its estimated time moves to where they are heard, but not
past another sentence that stays.

The owner can talk more than 10 dB softer than usual. Up to 16 dB below their level still counts as their voice
when the others are silent or have only a noise that is clearly quieter than the microphone.

These conditions are simple on purpose. Finer ones, which looked at where in the sentence the owner speaks, for
how long softly, and which sentence uses up their time, left 215 characters of the others in the Japanese
meetings below, and not 440. But each of them lost the owner's answer in some case, and losing it is the
greater harm.

The owner's level now also comes from single seconds, when neither the segments nor the captions tell it: from
10 seconds in which the microphone is 20 dB louder than the system track, and only when the others reach the
microphone. A whole segment or a caption then goes away only when they also do so in the minutes around it.

Measured on public conversations of two people with a track each (IngCrowd japanese-themed-dialogue 01 to 04)
and on AMI meetings with a headset each (EN2002a, EN2002b), 5 minutes of each. The voice of the others was
added to the microphone 15 to 25 dB below the owner, dull, late and with an echo. Counted are the characters
of the microphone's lines that stand in the reference of only one side. These meetings have no live captions; a
line to which captions added words is judged only as a whole.

| | Of the others: no rule | Before | Now | Of the owner: before | Now |
| --- | ---: | ---: | ---: | ---: | ---: |
| Japanese, 4 meetings | 1,237 | 1,010 | 440 | 2,821 | 2,821 |
| English, 2 meetings | 972 | 327 | 174 | 2,989 | 2,989 |

The same six meetings without the added voice, as with headphones, lose no sentence to this rule.

## Consequences

- An answer goes away with a sentence of the others when Whisper writes both without a mark between them and the
  answer is shorter than 1.2 seconds.
- A quiet remark made while someone else talks, more than 10 dB below the owner's usual
  level, is dropped as well. Owners with headphones are unaffected in practice: without
  leakage, the mic is rarely quieter than the system track during speech.
- Each two-track transcription decodes both tracks once more. That step was not timed on
  its own. Its peak memory equals the earlier decode of the same track: the mono buffer at
  the source rate (48 kHz for system audio) plus its 16 kHz copy, about 0.9 GB for an hour
  of system audio. Only one track is decoded at a time, and the Whisper model of the mic
  step has already been released.
- `eval/stt/reference.py` and the `meeting_cli` example can repeat this measurement on any
  private meeting with an exported transcript, printing numbers only.

## Update: quiet calls (2026-12-27, #564)

The rule needs to know when the others talk, and that was a fixed level of -45 dBFS on the system track. In a quiet
call their voices are partly below it, while the loudspeakers are turned up. So the speech on the system track is
now raised before the comparison:

- Three quarters of the speech in a usual call are quieter than -20 dBFS (measured: -17 to -21). Speech below that is
  raised to it, by at most 20 dB and by the same gain in the whole track. Louder speech stays as it is.
- Speech is what stands at least 10 dB above the noise in the 10 seconds around it, and is less than 15 dB below
  the level of the call. Steady noise, and typing far quieter than the voices, keep their level, because the owner's
  quiet words must not count as a leak of them.
- One level holds for the whole call. When a loud video or a loud participant makes up more than a quarter of the
  speech (or more than 5% of it, if it is 40 dB louder), the quiet voices are not raised, and the filter works as
  before.

Characters of the others under the owner's name in the six meetings of #557, with the system track made quieter:

| System track | Before the rule | Fixed level | Raised track |
|---|---:|---:|---:|
| As recorded | 2,209 | 614 | 614 |
| 10 dB quieter | 2,209 | 698 | 614 |
| 15 dB quieter | 2,209 | 1,044 | 631 |
| 20 dB quieter | 2,209 | 1,513 | 631 |
| 30 dB quieter | 2,209 | 2,209 | 808 |
| 20 dB quieter, with noise at -55 dBFS | 2,209 | 1,488 | 701 |

The owner loses 8 of 5,818 characters in every row of the raised track, as at the usual level. With headphones the
result is the same as at the usual level too. `eval/stt/reference.py` simulates the rule without this step; the
`meeting_cli` example includes it. The microphone's track of ADR-0085 uses the raised track too. Live captions do
not, because nobody knows the level of a call at its start.
