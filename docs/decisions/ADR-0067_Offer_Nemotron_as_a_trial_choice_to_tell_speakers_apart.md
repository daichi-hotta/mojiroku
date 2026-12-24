# ADR-0067: Offer Nemotron as a trial choice to tell speakers apart

- Date: 2026-12-23
- Status: Accepted. Nemotron is the default since
  [ADR-0070](ADR-0070_Tell_speakers_apart_with_Nemotron_by_default.md).
- Related: [ADR-0018](ADR-0018_話者ライブラリの声紋照合.md),
  [ADR-0028](ADR-0028_話者分離segmentationをpyannoteに差し替え.md),
  [ADR-0058](ADR-0058_Name_speakers_automatically_when_the_voice_clearly_matches_the_speaker_library.md),
  [ADR-0066](ADR-0066_Offer_Cohere_Transcribe_as_a_trial_choice_in_its_own_process.md)

## Context

Today pyannote finds the turns, TitaNet makes a voiceprint for each one, and clustering guesses how
many people there are. In meetings with one distant microphone this gives one person several labels.

Nemotron 3 Diarization (NVIDIA, OpenMDW-1.1, 109 MB as Q8_0) follows each speaker through the
recording instead. It also reports two people who speak at the same time. We ran both through the app's
code on three whole English meetings of the AMI corpus, recorded with one distant microphone (IS1009a,
TS3003a and EN2002b, with 14, 25 and 30 minutes and four people each). Each utterance of the
reference that lasts a second or more counts as one line.

| Three whole meetings, 525 lines | Today | Nemotron |
|---|---:|---:|
| Lines with the right person | 271 (52%) | 418 (80%) |
| Lines with the wrong person | 247 | 106 |
| Lines without a person | 7 | 1 |
| Speakers found, 4 are right | 11, 4, 8 | 4, 4, 4 |

The gain depends on the length. On six pieces of 5 minutes from such meetings both ways had 357 of 401
lines right. In a longer recording the clustering has more chances to go wrong.

`eval/diarization/score_lines.py` counts the lines.

Nemotron is also much faster. Three recordings of 10 minutes took 14 seconds instead of 204 on a Mac
(M3, 16 GB).

**For Japanese, the count and the first trial disagree.** The model card names English only, and there
is no Japanese reference. We took five Japanese recordings (3 to 67 minutes) in which the user had given
names to the speakers, and counted the lines that one label per person covers. That was 96% of 1,878
lines today and 71% with Nemotron. The count favours today's way, because the names were given to its
labels. But Nemotron often had two of the named people under one label. Joining labels with similar
voiceprints left it at 71%. The maintainer then tried Nemotron in the app (2026-12-24) and found it
better than today's way. That weighs more than a count whose reference comes from one of the two ways.

## Decision

- **Settings offers Nemotron as a second choice under "Speaker separation", marked as a trial.** The
  way of ADR-0028 stays the default, and nobody gets the new model without choosing it.
- **It runs in `mojiroku-stt`,** the program of ADR-0066, because transcribe.cpp runs this model too.
  The program sees from the model file what it has to do.
- **The core sends the recording in pieces of one minute** and gets all turns at the end. The result is
  the same as with longer pieces. A cancelled job stops the program at once.
- **TitaNet still makes the voiceprints,** because Nemotron makes none and the names of the speaker
  library depend on them. Each speaker gets one, from up to a minute of their longest speech without
  anybody else.
- **The limits for automatic names (ADR-0058) stay.** Between two pieces of 5 minutes from the same
  meeting, all 8 people who spoke enough in both reached a similarity of 0.80 or more with
  themselves. Two different people reached 0.65 at most. The limit is 0.75.
- The choice is stored with a job when it is queued, like the transcription model.
- When the program fails, the job fails with a message. It does not change to the other way by itself,
  because the user would then judge the wrong model.

## Alternatives

- **Replace pyannote now:** Nemotron separates at most eight people, because the model has eight fixed
  outputs, and one trial is not enough to change everybody's meetings.
- **Join labels by their voiceprints:** labels of one person were as similar (0.28 to 0.76) as labels
  of different people (0.13 to 0.67).
- **Use Nemotron's turns and cluster the voiceprints as today:** the clustering is what gives one
  person several labels.
- **Run the model through ONNX in the core:** sherpa-onnx 1.13.3 does not support it.

## Consequences

- With more than eight people, some share a label. Settings says so beside the choice.
- `mojiroku-stt` is now needed for two models. If one trial ends, the program stays for the other.
- Using Nemotron on more Japanese meetings decides whether it becomes the default, stays a choice or
  goes. The standard way has to stay for more than eight people. If Nemotron goes,
  `diarization/nemotron.rs` and one catalog entry can be deleted. Settings then falls back to the
  standard way.
