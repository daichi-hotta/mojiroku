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

## Consequences

- The first job after the update downloads 109 MB more. New installations download it with the other
  models, on the first recording.
- `mojiroku-stt` now runs in every job that separates speakers. On a Mac (M3) the app and the program
  took about 0.6 GB together, against 0.7 to 0.9 GB before.
- The Linux pipeline check still measures pyannote. The macOS app test runs the default.
