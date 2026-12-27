# ADR-0064: Answer questions about a meeting from the whole transcript and show the real lines

- Date: 2026-12-23
- Status: Accepted
- Related: [#37](https://github.com/daichi-hotta/mojiroku/issues/37),
  [ADR-0007](ADR-0007_要約llamaを別バイナリsidecarに分離.md),
  [ADR-0021](ADR-0021_FFI例外シールドと重処理直列化.md),
  [ADR-0030](ADR-0030_要約モデルを端末のメモリで段分けする.md)

## Context

A user wants to ask "what did we decide about the price?" and see where it was said. The detail view
has held a mock of this since v0.5. #37 planned it as local RAG: an embedding model, a store for
vectors and a search in front of the summary model.

The summary model holds 32,768 tokens, and about 32,000 of them are left for the transcript. We
estimate that this is 80 to 100 minutes of Japanese speech. The estimate assumes 300 to 350 characters
and 8 to 12 lines a minute, which nobody has measured on a meeting. A character takes about 0.68
tokens, and the time and name of a line take about 12.5 (counted on the Japanese transcripts in
`eval/summary/cases`). So most meetings fit as a whole, and a search would only take lines away from
the model. Since [ADR-0088](ADR-0088_Read_meetings_of_up_to_three_hours_whole_on_Macs_with_16_GB.md) the model
reads twice as much on a Mac with 16 GB.

A small local model invents things, and nothing in its text shows when it does.

## Decision

- **The summary model reads the whole transcript, and the question comes last.** There is no
  embedding model and no index. The model is the one that ADR-0030 picks for the minutes. It runs on
  the Mac, also when summaries use an own API key.
- A Mac without that model downloads it for the first question. The drawer names the size before the
  question is sent, because a user with an own API key may never have needed the model.
- **The app shows the lines behind an answer from the transcript, not from the model.** The prompt
  asks for the time of a line behind each statement. The app removes these times from the text and
  looks each one up. A time that matches no line is dropped.
- **An answer without a real line gets a warning.** It is still shown, because a correct answer can
  lack the time.
- For "the transcript does not say" the model has a fixed sentence, which the app recognizes.
- **When the middle of a long recording was cut, the answer says which part was not read.** Without
  this, "not found" would be false for a long meeting.
- Each question stands alone. The model does not see the earlier questions.
- Questions and answers stay until the app is closed. They are not written to the database and not
  to the log.
- A question waits for the permit for heavy work like a summary does, so a running translation of a
  transcript gives way to it (ADR-0062).

## Alternatives

- **Embeddings and a search (RAG):** it reads less per question, and questions over all meetings need
  it. For one meeting it adds a download, a store and a way to miss the line that matters.
- **Full-text search (`rec_fts`) in front of the model:** it needs no new model, but it finds only
  the words of the question. "Who was against it?" shares no word with the answer.
- **Show the quote that the model writes:** the model can change the words of a quote, and the user
  would take them for the transcript.
- **Hide an answer without a line:** it would also hide correct answers, and the user would not know
  why nothing came.
- **Keep the model in memory between questions:** the second answer would come faster, but 3 to 6 GB
  would stay in use while the user reads.

## Consequences

- Every question reads the whole transcript again. How long this takes on a real meeting is not
  measured yet.
- Quality on real meetings is not measured either. That decides whether a search is needed.
- A line that the model cites can be real and still not support the answer. The user sees the line
  and can play it.
