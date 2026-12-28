# ADR-0063: Take the chapters of a recording from its minutes

- Date: 2026-12-23
- Status: Accepted
- Related: [#39](https://github.com/daichi-hotta/mojiroku/issues/39),
  [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md),
  [ADR-0030](ADR-0030_要約モデルを端末のメモリで段分けする.md)

## Context

A long recording has no table of contents. The detail view has held a mock of one, "Chapters",
since v0.5. #39 asks for topics that a user can click to play the recording from there.

Since #222 the minutes end with such a list. Under Flow (話の流れ in Japanese) there is one line per
topic, `- mm:ss topic`. The time is copied from the transcript, because the prompt of the minutes
puts the start time in front of every line. Today it is only text.

## Decision

- **The topics of the minutes are the chapters.** The detail view reads them from the text of the
  minutes. A click on a time plays the recording from there, and a bar shows how long each topic
  took. The mock and its tab go away.
- Nothing new is stored, and there is no new job, model run or setting. Redoing the minutes redoes
  the chapters.
- The view reads the list only under that heading. "14:00" in another part of the minutes can be a
  time of day.
- A list that the view cannot read is shown as the text that it is, so nothing is hidden.

## Alternatives

| Alternative | Why not |
|---|---|
| A separate run of the summary model for chapters | It reads the whole transcript a second time with the largest model, holds the permit for heavy work (ADR-0021), and can disagree with the minutes beside it |
| Boundaries from embeddings of the lines | It needs another model on the user's Mac, and the topics still need the summary model for their names |
| Boundaries from pauses and changes of speaker | They mark turns in a conversation. A new topic often starts without either |

## Consequences

- Recordings with minutes from before v0.10.0 get chapters once the user redoes the minutes.
- Without minutes there are no chapters.
- The chapters are only as good as the minutes. Nobody has checked the topics and their times on
  real meetings yet, and #39 stays open for that.
- The local summary model reads at most 32,768 tokens, which is roughly 80 to 100 minutes of speech
  (estimated from sample transcripts, not measured on a meeting). Since
  [ADR-0088](ADR-0088_Let_the_local_model_read_twice_as_much_on_Macs_with_16_GB.md) a Mac with 16 GB reads
  twice as much. From a longer transcript it gets
  the first 60% and the last 40% of what fits, and the topics in between are missing. A note at the
  top of the minutes names the part that is left out
  ([#399](https://github.com/daichi-hotta/mojiroku/issues/399)). Covering all of it is a later step.
- A provider that the user connects with their own API key gets the whole transcript from the app,
  so this limit does not apply there.
