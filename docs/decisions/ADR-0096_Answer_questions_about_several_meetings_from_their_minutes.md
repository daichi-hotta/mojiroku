# ADR-0096: Answer questions about several meetings from their minutes

- Date: 2026-12-30
- Status: Accepted
- Related: [ADR-0064](ADR-0064_Answer_questions_about_a_meeting_from_the_whole_transcript_and_show_the_real_lines.md),
  [ADR-0088](ADR-0088_Let_the_local_model_read_twice_as_much_on_Macs_with_16_GB.md),
  [ADR-0095](ADR-0095_Remove_a_passage_by_silencing_it.md)

## Context

"What did we agree with this customer?" often has its answer in more than one meeting, and a later
meeting can change what an earlier one decided. A question so far reads one transcript. The roadmap
planned a search with embeddings (RAG) for questions over all meetings, with a spike first.

The history can already be narrowed by tag, person, month and search, and recordings can be chosen in
it. Minutes are short: those of an hour are often 1,100 to 1,350 Japanese characters, 3 to 4 KB, so the
smallest context holds those of more than 20 meetings.

## Decision

- **The user chooses the recordings, and the local summary model reads their minutes.** There is no
  embedding model, no index and no transcript in the prompt. A recording without minutes gives its
  summary, else the newest text of another template. One without any is not read, and the drawer says
  how many those are.
- The minutes stand in order of date, each under a number, a day and a title. The model writes the
  number behind each statement. The instruction asks for the newer meeting when two differ. In Japanese it
  also asks for one meeting per sentence or point.
- **The app shows the meetings behind an answer**, and a click opens them. A number that no meeting has
  is removed. An answer without a meeting gets a warning, as in ADR-0064.
- **At most 90,000 bytes of minutes are read, the newest first.** The answer says how many of the oldest
  were left out.
- As in ADR-0064: always the model on this computer, each question stands alone, and nothing is stored.
  The question and its answers stay until the app is closed, and the history leads back to the last one.
- Removing a passage (ADR-0095) from one of the recordings, or deleting it, stops a running question about
  them and drops the answers.
- An imported file has only the day on which it was added. The prompt and the list say so ("added"), because
  that day does not tell which meeting is newer. With such a file the prompt also asks not to take it as
  newer because of its place. How well the models follow this is not measured.
- Minutes older than the last change of their transcript are read too, also those kept after a passage was
  removed (ADR-0095). The list below the answer marks them, as the recording's page does.

## Measured

Ten invented meetings with a date, a budget and a price that change, two customers with alike topics, and
14 questions, of which three have no answer in the minutes. Two seeds each, so 28 answers per cell, on the CPU of a Linux machine. "Right"
means that every expected fact is there and every expected meeting is named.

| Model | Japanese | Japanese, without the rule of one meeting per sentence | English | English, with that rule |
| --- | --- | --- | --- | --- |
| Qwen3.5-4B | 24 | 24 | 26 | 25 |
| Qwen3.5-9B | 27 | 24 | 25 | not measured |

No answer had a number or date that the minutes and their days do not support. The mistakes: a list of tasks lacked
one or held one that is not theirs, the 4B once did not find an answer that is there, and it answered a
question about the cost of ads with the whole budget. All but five lines named their meeting.

At the limit, with the ten meetings among 25 others and 90 KB of minutes, the 4B got 13 of the 14 Japanese
questions right with one seed. The mistake was again a list of tasks: two were missing and one belonged to
somebody else. The 9B is not measured there yet.

## Alternatives

- **Embeddings and a search:** needed for a question over hundreds of meetings that nobody narrowed
  down. It adds a download and a store, and it can miss the meeting that matters.
- **The transcripts of all chosen meetings:** two or three meetings fill the context.
- **Let the full-text search pick the meetings:** it finds only the words of the question.

## Consequences

- What the minutes leave out cannot be found. The page of the recording still answers from the whole
  transcript.
- The model can give a task to the wrong person, as with one meeting. The user sees the meeting and can
  open it.
- Real minutes and the time on a Mac are not measured.
