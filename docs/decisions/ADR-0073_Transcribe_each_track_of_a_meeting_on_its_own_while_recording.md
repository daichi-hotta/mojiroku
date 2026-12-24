# ADR-0073: Transcribe each track of a meeting on its own while recording

- Date: 2026-12-24
- Status: Accepted
- Amends: [ADR-0017](ADR-0017_会議モードのシステム音声キャプチャ.md) (live captions from mixed audio),
  [ADR-0048](ADR-0048_Save_the_live_transcript_next_to_the_final_transcript.md) (what a saved caption holds),
  [ADR-0050](ADR-0050_Drop_meeting_mic_segments_that_are_leaked_remote_audio.md) (leaks in live captions),
  [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md), [ADR-0024](ADR-0024_バックグラウンドジョブ基盤.md),
  [ADR-0037](ADR-0037_Optional_local_live_translation.md),
  [ADR-0061](ADR-0061_Transcribe_each_part_of_a_meeting_in_the_language_chosen_at_that_time.md) and
  [ADR-0062](ADR-0062_Translate_a_saved_transcript_in_the_background_and_keep_one_translation_per_line.md)
  (live captions wait for the permit instead of skipping a turn)
- Related: [#472](https://github.com/daichi-hotta/mojiroku/issues/472),
  [#473](https://github.com/daichi-hotta/mojiroku/issues/473),
  [#474](https://github.com/daichi-hotta/mojiroku/issues/474)

## Context

The live worker mixed the microphone and the sound of the Mac into one signal and gave it to Whisper.
The captions could not tell the user's words from those of the others. When both talked at the same
time, Whisper wrote one of them or a mixture. The captions also had no times, so nothing could compare
them with the final transcript.

The final transcript has always used the two tracks separately (ADR-0017).

## Decision

- **Each track is transcribed on its own, one after the other**, in the same turn on the GPU
  (`HEAVY_ML_JOB`). The sound of the Mac comes first, because the user waits for the words of the others
  and knows their own. Each track shows its captions as soon as they are there.
- **A track where nobody talks costs no Whisper run.** The Silero VAD decides, in about 20 ms.
- **The captions wait in line for the GPU.** Before, the worker looked every 3.5 seconds whether the GPU
  was free. With live translation on it rarely was, because one translation follows the other. Now the
  captions come right after the translation that is running. What is said during the wait is kept, up to
  28 seconds.
- **A window with up to 8 seconds of speech uses the short encoder context** (`audio_ctx` 512) that
  dictation uses since #445. For dictation it took 0.4 instead of 1.5 seconds on an M3
  ([ADR-0065](ADR-0065_Dictate_into_other_apps_without_a_language_model.md)).
- **Two kinds of window get the whole encoder context of 30 seconds.** One has at most 3.5 seconds of
  speech. There the short context turned replies into sentences that nobody said: 「うんうん」 became
  「おわり。おわり。」 or "I know you're crying". The other is a window in the short context whose text Whisper
  does not believe itself (mean log probability of the text below -1). It is transcribed again.
- **A caption knows its track and when it was said.** On the screen it is a bubble: the user's own voice
  on the right, all others on the left, in the order in which people began to speak. A screen reader
  hears "You" or "Others" before the text. Without the microphone everything is on the left.
- **What the microphone hears of the others does not appear again on the right.** The rule is that of
  ADR-0050. That rule needs three clear lines of the user first. Until then a part of the microphone
  counts as a leak only if the sound of the Mac is active and 10 dB louder, and the levels of both tracks rise
  and fall together (correlation of at least 0.6 over the part and the second before and after it, with
  up to 400 ms of delay). A leaked part is silenced before Whisper runs, because Whisper turns it into a
  copy or a stock phrase.
- **Talking without a pause no longer loses text.** Before, 14 seconds without a finished line were
  dropped. Now their lines become final as they are.
- **SQLite schema v16** adds `track`, `start_ms` and `end_ms` to `live_captions`. They are null in
  recordings from before. The times are those of the recording: Stop shifts them by `mic_offset_ms`, as
  in the final transcript, so #474 can compare the two.
- Caption IDs stay unique in a meeting, and saved translations still find their caption by it. Even
  numbers are the sound of the Mac and odd ones the microphone, so an ID no longer tells the order.
  Captions and translations are sorted by time.

The code is in `mojiroku_core::live`, without the worker thread and the screen, so that it can be tested
with made-up speech and used again for other recordings.

**A recording of only the microphone (#473) uses the same worker with one track, and the same screen.** One
microphone hears everybody in the room, so there are no sides: the captions are plain rows in one column.
Captions, translations and language switches are saved as in a meeting. A meeting and a microphone
recording never run at the same time, because they share the worker.

**A saved meeting keeps the sides.** Both the captions shown until the final transcript exists and the final
transcript are bubbles. There the lines of the speaker `self` are on the right, and a speaker is named once
for lines in a row. Captions from before schema v16, microphone recordings, files and a final transcript
without any known speaker (a meeting in which only the microphone had sound) stay plain rows. While
the final transcript is being made, its progress is a bar above the captions, so they can be read at once.

## Alternatives

| Alternative | Reason not selected |
|---|---|
| Keep the mixed text and give each line to the louder side | One run per tick, but words said at the same time stay lost, and one line can hold both sides. It was the way back if two runs had been too slow. |
| Tell speakers apart while recording | Also separates several people on the left, but needs another model all the time, and its groups change while it listens. |
| One worker per track | The turn on the GPU is shared anyway, and Whisper would be in memory twice. |

## Measured

`eval/stt/live.py` on a MacBook Pro (M3, 16 GB) with other apps open: 16 FLEURS sentences on
two sides, live translation on, one run each. "Before" is the mixed audio of v0.12.0; in Japanese it ran
twice, and the table has the better run. "Now" is before the rule for replies (see [Replies](#replies)).
Only one turn in each conversation began before the other side had
finished, so words said at the same time were hardly measured.

| | Wrong (ja: characters, en: words) | Sentences lost | On the screen after (mean / 90%) | Translation (mean) | GPU use |
|---|---|---|---|---|---|
| Japanese, before | 25.6% | 3 of 16 | 7.7 / 13.7 s | 4.3 s | 78% |
| Japanese, now | 3.4% | 0 | 5.2 / 10.0 s | 6.0 s | 80% |
| English, before | 31.0% | 4 of 16 | 9.3 / 16.2 s | 5.3 s | not recorded |
| English, now | 6.1% | 0 | 3.8 / 7.0 s | 5.1 s | 83% |

- Separate tracks alone lost 1 (Japanese) and 2 (English) sentences of 16. Waiting in line for the GPU
  brought it to 0.
- With the other side 22 dB quieter in the microphone and no translation, 2.5% of the characters were wrong,
  no sentence was lost, and no words of the others were on the right at the end.
- Other apps used 40 to 57% of the GPU between the runs. Real meetings were not measured.

### Replies

FLEURS has only sentences that somebody reads, so it did not show what the short encoder context does to
replies. These numbers come from public conversations with one track for each person and a transcript
written by hand: ten in Japanese (`IngCrowd/japanese-themed-dialogue`) and eight meetings in English (AMI).
Japanese is counted in kana, so that spelling does not count. In the Japanese recordings 05, 06 and 08 the
transcript names the two tracks the wrong way round, so they were swapped back.

120 clips, 10 for each language and each of six lengths:

| Wrong letters (ja) or words (en) | Short context up to 8 s | Always the whole context | This rule |
|---|---|---|---|
| Japanese, up to 2 s of speech | 70 of 92 | 32 | 32 |
| Japanese, 2 to 8 s | 165 of 1,066 | 219 | 164 |
| English, up to 8 s | 154 of 620 | 156 | 154 |

The windows with up to 8 seconds of speech that the worker would have in the first minute or so of two of the
Japanese conversations, both sides, 65 windows with 788 letters. Each window ran in both contexts, and the
last column takes the text that the rule would choose:

| | Short context up to 8 s | Always the whole context | This rule |
|---|---|---|---|
| Letters made up | 283 | 100 | 120 |
| Letters missing | 138 | 114 | 98 |
| Windows with mostly made-up text | 11 | 2 | 2 |
| Whisper per window, with the times of the M3 above | 0.4 s | 1.5 s | 1.0 s |

On the M3 with live translation, the real worker played three minutes of one of these conversations, three
times before the rule and twice with it:

| | Before | With the rule |
|---|---|---|
| Wrong letters, one run each | 215 of 1,178 (18%) | 177 (15%) |
| On the screen after (mean of each run) | 5.7 to 6.2 s | 5.5 and 6.7 s |
| Translation (mean of each run) | 4.2 to 4.6 s | 4.2 and 4.8 s |
| Captions without a translation, because newer ones waited | 31 to 40 | 39 and 52 |
| GPU use | 87 to 90% | 90 and 91% |

With the rule, the last sentence before the end of the audio was not on the screen in either run. It began three
seconds before the end. The final transcript has it. One run each of the Japanese FLEURS conversation had
2.5% wrong characters before and 3.2% with the rule, and the words came after 3.2 and 3.4 seconds.

If the short context gives no text at all, there is no second try. As a dictation, 4 of the 120 clips gave no
text. The whole context gave none for 3 of them either, and wrote 「さようなら。」 for a 「うん」.

A context in between (`audio_ctx` 768) was not better than the short one for replies. A dictation keeps the short
context for them, because somebody waits for it and rarely says only 「うんうん」.

## Consequences

- In Japanese a translation takes longer than before (6.0 instead of 4.3 seconds, measured before the rule for
  replies), because the captions no longer give up their turn.
- A leak that is as loud as the user's own voice still appears on the right, as in the final transcript.
  Until the user has said three clear lines, so does one that is less than 10 dB quieter than the Mac.
- Several people on the left are not told apart. The final transcript does that.
- An older `mojiroku-mcp` refuses the database until it is rebuilt with schema v16.
