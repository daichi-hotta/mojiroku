# ADR-0076: Find the transcript line of a decision by its words

- Date: 2026-12-24
- Status: Accepted
- Related: [#38](https://github.com/daichi-hotta/mojiroku/issues/38)

## Context

The digest of a recurring meeting lists what earlier meetings decided and what is still to do. To check an
item, the user has to hear or read the place where it was said. The minutes are Markdown, and their
decisions and to-dos have no time. Only the topics under "Flow" have one, and a topic can last ten minutes.

## Decision

- **A click on an item compares its words with the words of the transcript** and opens the passage that
  shares the most of them. A passage has one to three lines. Rare words count more than common ones, and
  long passages count less, because they have any word more easily.
- Words are compared as they are written: numbers, English words, and pairs of neighbouring kanji or
  katakana. English words lose endings such as -s, -ing and -ed and are cut to six letters. Hiragana is
  left out, because it is mostly grammar. So are the owner, the due date and labels such as "Speaker 3",
  which nobody says. The name of a speaker (ADR-0082) counts only when somebody in the meeting says it.
  No model runs.
- **If the best passage has less than a fifth of the weight of the item's words, no line is opened.** The
  recording opens and a message says that no line was found.
- The result is not stored. A corrected transcript or new minutes need no update of it.

## Alternatives

- **Ask the model to write a time next to each decision:** existing minutes would have none, the text would
  carry times that the user did not ask for, and every change of the minutes prompt needs a new check of
  both models (`eval/summary/README.md`).
- **Ask the model at the click:** the long prompt takes many seconds on a Mac without much memory, and the
  model may be busy with a summary.
- **Prefer lines within a topic of "Flow" that fits:** no clear gain. Two fewer of the 79 items below were
  right, and seven more of the 606 sentences.
- **Prefer the later of two similar passages**, because a decision comes at the end of a discussion: one more
  item was right, and nine fewer sentences.
- **Embeddings:** would find an item in other words, but the app would have to ship another model.

## Consequences

- 69 of 79 decisions and to-dos of real model outputs open an accepted line. They come from four short
  meetings and two real ones (AMI corpus). `summary_eval_cli sources` prints the line of each item.
- On a larger set, the public QMSum test meetings, 465 of 606 sentences about 35 real meetings lead into the
  passage that people had marked. 122 lead to another place and 19 to none. A random line would be right
  for 8 of 100 sentences.
- **A wrong line is possible**, most often the place where a topic comes up first instead of the one where
  it was decided. The line is outlined, so the user sees at once whether it fits.
- An item in other words than the transcript, such as English minutes of a Japanese meeting, finds a line
  only through numbers and names.
