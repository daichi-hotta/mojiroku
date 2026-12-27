# ADR-0088: Let the local model read twice as much on Macs with 16 GB

- Date: 2026-12-27
- Status: Accepted
- Related: [ADR-0030](ADR-0030_要約モデルを端末のメモリで段分けする.md),
  [ADR-0063](ADR-0063_Take_the_chapters_of_a_recording_from_its_minutes.md),
  [ADR-0064](ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md),
  [#399](https://github.com/daichi-hotta/mojiroku/issues/399)

## Context

The local summary model got at most 32,768 tokens. Of a meeting over roughly 100 minutes the middle was left
out, so its decisions and to-dos were missing from the minutes. A note only said which part was not read.

The limit came from Qwen2.5-7B, which was trained for 32,768 tokens. Qwen3.5, the model since ADR-0030, was
trained for 262,144. What stands in the way is memory, because llama.cpp reserves the whole context when it
starts. With Qwen3.5-4B and 9B this is 1,024 MB for 32,768 tokens, also for a meeting of five minutes.

We joined five public meetings (AMI ES2011b, IS1003b, TS3011a, ES2011c, IS1003a) into one of two hours, about
40,000 tokens. The old limit left out about 28 minutes in its middle. Read whole:

| Read | Tokens | Model | Decisions found |
|---|---:|---|---|
| 29 minutes | 9,354 | Qwen3.5-4B | 7 and 8 (two runs) |
| 54 minutes | 17,952 | Qwen3.5-4B | 7 and 8 |
| 76 minutes | 24,797 | Qwen3.5-4B | 9 and 8 |
| 108 minutes | 35,264 | Qwen3.5-4B | 7, from the start, the middle and the end |
| 108 minutes | 35,264 | Qwen3.5-9B | 7, from the start, the middle and the end |

The list of topics for the whole two hours had no gap (one run of the 4B, with the prompt from before #491). At
108 minutes the to-dos of the 4B ended in `(Speaker 1: 54:00)`, so the app finds no owner there and the name
stays in the text. The 9B, which a Mac with 16 GB gets, wrote owners as asked.

## Decision

- **The context is as large as the transcript needs**, in steps of 2,048 tokens. A talk of five minutes takes
  128 MB and not 1,024 MB (what llama.cpp reports on Linux). The text of the model stays the same.
- **On a Mac with 16 GB or more the limit is 65,536 tokens**, twice as much as before. For the longest meetings
  this should take 2 GB beside the 5.7 GB of Qwen3.5-9B, calculated from the same report.
- **Below 16 GB, and on Windows, the limit stays at 32,768.** On a Mac with 8 GB, Qwen3.5-4B with 2 GB for the
  context would use nearly all memory that macOS gives to the GPU. A PC can fall back to its processor, where
  a prompt of 60,000 tokens could run into the time limit of one hour.
- **When the larger context does not fit in memory, the sidecar tries again with 32,768 tokens.** Minutes with a
  gap are better than none.
- The limit is never above what the model was trained for, so Qwen2.5-7B stays at 32,768.
- Minutes, summaries and questions about a meeting share the limit. An automatic title keeps 32,768: it does not
  need the middle of a meeting, and the captions of the next recording wait while it is made.

## Alternatives

- **Summarize a long meeting in parts and merge the parts:** it has no limit on length. It needs a second pass
  that can lose or double decisions, and it is only needed for the longest meetings.
- **A context in 8 bits:** it halves the memory. We did not measure what it does to the text.

## Consequences

- 65,536 tokens hold 160 to 200 minutes, depending on how dense the speech is (the Japanese estimate of ADR-0064
  and the rate of the English meetings above). Of a longer meeting the middle is still left out, and the note
  still names it.
- The minutes do not get longer with the meeting, so a long meeting gets a coarser list of decisions.
- Not tried on a real Mac yet: the memory and the time for a meeting of two to three hours.
