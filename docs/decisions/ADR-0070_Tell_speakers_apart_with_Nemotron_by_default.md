# ADR-0070: Tell speakers apart with Nemotron by default

- Date: 2026-12-24
- Status: Accepted. Supersedes the default in
  [ADR-0028](ADR-0028_話者分離segmentationをpyannoteに差し替え.md) and the trial status in
  [ADR-0067](ADR-0067_Offer_Nemotron_as_a_trial_choice_to_tell_speakers_apart.md).
- Related: [ADR-0018](ADR-0018_話者ライブラリの声紋照合.md),
  [ADR-0058](ADR-0058_Name_speakers_automatically_when_the_voice_clearly_matches_the_speaker_library.md)

## Context

ADR-0067 added Nemotron as a choice in Settings. On three whole English meetings it gave 80% of the
lines to the right person, against 52% with pyannote and clustering, and it was about 15 times as
fast. For Japanese we only had a count that favours the earlier way. The maintainer then tried
Nemotron in the app on 2026-12-24 and found it better.

The model has eight fixed outputs, one per person. This cannot be raised without training a new model.
With more people, some of them share a label. Clustering has no such limit. We expect that few people
record meetings of more than eight.

## Decision

- **Nemotron tells speakers apart unless the user chooses otherwise.** The empty value of
  `diarization_model` in settings and jobs now means Nemotron, so existing installations change with
  the update. Nobody could store another value before, because no release had the choice.
- **Settings keeps pyannote with clustering as "More than 8 people".** The choice stores the file name
  of the segmentation model. The user makes it, because the app cannot count the people beforehand.
- **When Nemotron cannot be downloaded, pyannote separates the speakers of a new transcript.** A Mac
  without a network that has the earlier models must still finish its transcripts after the update.
  Any reason counts, because an error here would throw away the finished text. The user is not told;
  one line goes to standard error. The next job tries the download again. The two models of the
  earlier way therefore stay protected from deletion.
- **Separating the speakers again does not fall back.** It shows the download error, and the recording
  keeps the speakers it has. Whoever starts it wants the result of the chosen way.
- **When Nemotron is there and fails, the job still fails with a message,** as in ADR-0067. Changing
  silently would hide a broken program from us and from the tests.
- `TranscriptionOptions::default()` in the core uses pyannote, because Nemotron needs the path of the
  `mojiroku-stt` program. The app always sets both.

## Alternatives

- **Keep it a choice until there are more trials:** the user has to know about it first. The earlier way
  stays one click away if somebody meets a worse result.
- **Change to clustering by itself when all eight outputs are used:** eight labels do not say whether a
  ninth person spoke, and a meeting of exactly eight would run twice.
- **Remove pyannote:** nothing would be left for larger meetings.
- **Ask how many people speak and give the number to pyannote:** measured on 2026-12-24 (#482), see
  below. Even with the right number it stays behind Nemotron, which takes none. For more than eight
  people this is not known.

## Does the number of people help?

Measured after the decision on 11 whole recordings, almost 6 hours, with `diarize_cli --speakers`. The
lines are counted as in ADR-0067, so the first row repeats its numbers. pyannote takes the number as
`num_clusters`, and the consolidation follows as usual. To save time, everything pyannote does before the
clustering ran once per recording and was used again for the other numbers, through a patched build of
sherpa-onnx 1.13.3. We compared its result with the official library on one recording (IS1009a, with
the threshold): it was identical.

| Lines with the right person | Lines | pyannote, threshold | right number | one too many | one too few | Nemotron |
|---|---:|---:|---:|---:|---:|---:|
| English, the 3 meetings of ADR-0067 (4 people) | 525 | 52% | 68% | 61% | 61% | **80%** |
| English, 5 more meetings (3, 3, 4, 4 and 5 people) | 1,493 | 74% | 69% | 77% | 63% | **83%** |
| Japanese, 3 conversations (2 people) | 1,368 | 68% | 74% | 74% | 54% | **93%** |
| All | 3,386 | 68% | 71% | 73% | 59% | **87%** |

- **The right number makes pyannote better in 6 recordings and worse in 5.** The clustering often gives
  one of its clusters to a small part of the speech and then puts two people into another one.
- **Nemotron is ahead of pyannote with the right number in all 11,** and it found the right number of
  people by itself in 10. In the other one it found 4 instead of 3. Joining the extra label to the
  right person would gain 5 lines of 409.
- **Other uses of the number do not change this.** Besides the way in the table we tried four: keep all
  clusters that the number made; keep the clusters of the threshold that speak longest; join the most
  similar of them until the number is right; and the same with five more rounds of assigning the turns.
  Even the best of the five ways, chosen for each recording afterwards, reaches only 79%. These four
  were a trial outside the repository, and their code was not kept.
- **So the app does not ask for a number in meetings of up to eight people.**
- **Where pyannote still runs, this stays open:** for "More than 8 people", and when Nemotron cannot be
  downloaded. There the number would replace the threshold, not Nemotron. It helped a little over all
  recordings (68% to 71%), but it made five of them worse, and one person too few costs more than the
  right number gains. Measure larger meetings before asking there.

The English meetings are from the AMI corpus with one distant microphone (IS1009a, TS3003a, EN2002b;
ES2004a, IS1009d, EN2001d, EN2002c, EN2003a). The Japanese ones are phone conversations of half an hour
from Magic Data, with both sides mixed into one track, so they are cleaner than a meeting in a room. We
found no public Japanese recording of three or more people with speaker times. Meetings of more than
eight people were not measured.

## Consequences

- The first job after the update downloads 109 MB more. New installations download it with the other
  models, on the first recording.
- `mojiroku-stt` now runs in every job that separates speakers. On a Mac (M3) the app and the program
  took about 0.6 GB together, against 0.7 to 0.9 GB before.
- The Linux pipeline check still measures pyannote. The macOS app test runs the default.
