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
  text of the transcript and the instruction, and nothing about names. The app puts the names into its
  answer on the Mac.
- **So does a local model for a name that it cannot write.** Japanese output has no Chinese characters that
  Japanese does not use (ADR-0043), such as the 张 of 「张伟」. The prompt keeps the number, and the app puts in
  the name.
- **A name given after the minutes were made goes into them too.** The first name of a speaker takes the
  place of 「話者2」 or "Speaker 2" in the saved text, the to-dos and their owners. It is a replacement in the
  database, without a model, so ticked to-dos stay ticked.
- **「自分」, "Me" and the earlier `self` are replaced only as the owner of a to-do**, because they are ordinary
  words. For a cloud AI the user is 「話者0」 or "Speaker 0", which is none, so the name goes in everywhere.
- **A label that is left after a later name gives a notice** that the minutes may be out of date, because making
  them again helps. Fresh minutes get none for it.
- **A changed or removed name is not replaced.** Minutes that may hold the old name get the same notice.
  Another person in the meeting can have said that name, and it would then change there as well. Minutes
  often use only the family name, and the app cannot tell where that ends in 「佐藤花子」. The first
  character is therefore enough for the notice, and so is a Japanese name in minutes without any Japanese.
- **A name given or changed while minutes are being made** counts as given or changed right after.
- **Minutes from before a new speaker separation are left alone**, because their numbers can mean other
  people. The same goes for minutes from before a speaker added by hand was removed, whose number is free again. `summaries.stale` is 1 for them and 2 for minutes that are out of date for another reason.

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
- 「話者2、3日までに」 has a date after the comma, so the name goes in there. A number counts as another
  speaker unless it is a time or a date or has a unit such as 日, 時 or 人. `Speaker 2, 10 copies` therefore
  keeps its number.
- Some minutes get the notice without need, for example when an old name begins with a common character.
- Minutes that were out of date before this change count as made before a new separation.
- The numbers of the comparison are in
  [`eval/summary/README.md`](../../eval/summary/README.md#results-with-the-names-of-the-speakers).
