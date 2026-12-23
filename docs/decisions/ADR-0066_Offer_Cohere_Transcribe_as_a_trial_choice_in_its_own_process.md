# ADR-0066: Offer Cohere Transcribe as a trial choice in its own process

- Date: 2026-12-23
- Status: Accepted
- Related: [ADR-0005](ADR-0005_STTエンジンにwhisper-cppを採用.md),
  [ADR-0007](ADR-0007_要約llamaを別バイナリsidecarに分離.md),
  [ADR-0031](ADR-0031_VAD区間の間に無音を挟み無音入力は空の文字起こしにする.md),
  [ADR-0059](ADR-0059_Give_Whisper_a_list_of_terms_before_every_audio_window.md)

## Context

Cohere Transcribe 2.0 (Apache-2.0, 1.40 GB as Q4_K_M) makes fewer mistakes than Whisper turbo on read
speech, and it is faster. We joined the 20 FLEURS recordings per language of `eval/stt` into one file
each, brought them to the same level and sent both models through the app's pipeline on the same Mac
(M3, 16 GB). The times include loading the model.

| Same file, same Mac | Whisper turbo | Cohere |
|---|---:|---:|
| Japanese, character error rate | 3.6% (38 of 1,058) | 1.2% (13 of 1,058) |
| Japanese, seconds for 287 s of audio | 13.2 | 8.9 |
| English, word error rate | 6.0% (28 of 467) | 3.4% (16 of 467) |
| English, seconds for 221 s of audio | 12.8 | 7.8 |

`eval/stt/run.py --comparison cohere` compares the two on the single recordings. In a published
comparison on Japanese technical meetings the distance to Whisper large-v3 was smaller, 7.4% against
8.3%. Nobody has measured Cohere with mojiroku on a real Japanese meeting.

whisper.cpp does not run this model. transcribe.cpp (MIT) does, and it brings its own copy of ggml.

## Decision

- **Settings offers Cohere as a third choice, marked as a trial.** Whisper turbo stays the default,
  and nobody gets the new model without choosing it.
- **It runs in a program of its own, `mojiroku-stt`,** for the reason of ADR-0007: two copies of
  ggml in one binary link and then fail silently. The core starts it for one transcription, sends the
  audio through stdin and stops it at the end.
- **The core finds the speech with the same Silero step as for Whisper** and sends windows of up to
  28 seconds. The model takes 35 seconds at once, and beyond that the library cuts by itself, which
  can fall into a sentence. A full window ends at the longest pause of its second half. Speech without
  a pause is cut at its quietest place.
- **When the model stops early in a window, each half gets one more try.** What comes back then is
  kept, because an error would cost the user the whole transcript.
- **Each sentence becomes a line**, and a pause of 1.5 seconds starts a new one. The model returns one
  text per window, and speaker names and playback need shorter lines.
- **Live transcription and dictation (ADR-0065) stay on Whisper turbo.** The Cohere model cannot stream.
- **The list of terms (ADR-0059) has no effect with Cohere,** because the model takes no prompt.
  Settings says so beside the choice.
- When the program fails, the transcription fails with a message. It does not change to Whisper by
  itself, because the user would then judge the wrong model.

## Alternatives

- **Replace Whisper:** live transcription and the list of terms need it, and the numbers above do not
  come from meetings.
- **Run Whisper through transcribe.cpp too:** one library would be enough, but every setting that
  mojiroku tuned for whisper.cpp would have to be measured again.
- **The smaller "nano" version (0.53 GB):** it wrote a sentence for five seconds of silence.
- **Haas-ja v1.5:** it is Japanese only and about as accurate as Whisper turbo on the same recordings.

## Consequences

- The app gets a third bundled program. It has to be signed like the others.
- Transcribing took about 1.7 GB of memory on that Mac, against 1.4 GB with Whisper turbo.
- A trial on a real Mac decides whether Cohere stays, becomes the default or goes. If it goes, the
  crate, `stt/helper.rs` and one catalog entry can be deleted. Settings then falls back to turbo.
