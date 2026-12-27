# ADR-0082: Use the names of the speakers in minutes made on this Mac

- Date: 2026-12-27
- Status: Accepted
- Related: [#551](https://github.com/daichi-hotta/mojiroku/issues/551), ADR-0058, ADR-0076

## Context

The transcript on the screen shows the names that the user gave to the speakers. The summary prompt did not
have them: each line began with a number, so the minutes said "owner: Speaker 2" for a person whom the user
had named. When somebody in the meeting said a name, the model used both, and one person had two names in one
list of to-dos.

## Decision

- **A model on this Mac gets the names.** A line of the prompt begins with the display name of its speaker,
  or with the number when there is none. The user's own voice without a name is 「自分」 or "Me".
- **A cloud AI with the user's own key keeps getting the numbers.** The privacy policy says that it gets the
  text of the transcript and the instruction, and nothing about names.
- **A name given after the minutes were made goes into them too.** The first name of a speaker takes the
  place of 「話者2」 or "Speaker 2" in the saved text, the to-dos and their owners. It is a replacement in the
  database, without a model, so ticked to-dos stay ticked.
- **A changed or removed name is not replaced.** Minutes that may hold the old name get the notice that they
  may be out of date. Another person in the meeting can have said that name, and it would then change there
  as well.
- Minutes that are out of date already are left alone. After a new speaker separation, their numbers can
  mean other people.

## Alternatives

- **Replace the numbers only when the minutes are shown:** nothing stored would change, but the export, MCP,
  the search for a line (ADR-0076) and the comparison of a ticked to-do would each need the same step.
- **Replace the numbers after the model has answered, and keep them in the prompt:** the model would go on
  mixing a name that it heard with a number.
- **Only the family name:** the app cannot tell which part of a name that is.

## Consequences

- The names make the prompt a little longer. In a meeting too long for the model, slightly more of it is
  left out.
- 「話者2人」 is a number of people and 「話者2と3」 names two speakers. Both stay as they are.
- A summary that is being made while a speaker gets a name keeps the number.
- The numbers of the comparison are in
  [`eval/summary/README.md`](../../eval/summary/README.md#results-with-the-names-of-the-speakers).
