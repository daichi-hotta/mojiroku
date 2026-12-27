# eval/summary: what the summary models get wrong

Two checks for #190. `run.py` lets the app's own models work on short meetings and counts what is missing
or wrong. The meetings are invented, except for the two `*-materials`. `score.py` lists numbers and names in
one summary that its transcript does not contain. Both use the standard library only.

## run.py: the shipped models on short meetings

```bash
cargo build --release --locked -p mojiroku-llm
cargo build --release --locked -p mojiroku-core --example summary_eval_cli
python3 eval/summary/run.py <folder with the 4B and 9B .gguf> target/release/mojiroku-llm \
  target/release/examples/summary_eval_cli <output folder> [--quick]
```

`summary_eval_cli` builds the prompts and reads the outputs with the app's own code, so the check sees
what a user would see. Each folder in `meetings/` has a transcript and an `expected.json` with regular
expressions.

| Output | Counted as a problem |
|---|---|
| Minutes | A decision or a to-do that is missing. A to-do needs its task, owner and due date in one item. Also a decision that the meeting left open, an owner where nobody took a task (`*-no-owner` and `*-materials`), and anything under a heading for which the meeting has nothing (`*-small-talk`, `*-all-done`) |
| Answers to questions (#37) | The fact is missing, or none of the shown lines is the right one. For a question that the meeting does not answer: the answer shows a line |
| Translation (#40, 9B only) | A line without a translation or in the wrong language, or a fact that got lost |
| Every summary | What `score.py` finds |

The `pipeline` job runs `--quick` with both models when `eval/pipeline/production_summary.py` changes,
every week and before a release. The quick selection has two meetings and translates only the lines with
an expected fact. The counts are in the job summary. Neither a bad count nor an error fails the job.

### Results

Both models on all transcripts, with the prompts that the app builds:

| | 4B before | 4B after | 9B before | 9B after |
|---|---|---|---|---|
| Minutes written | 22 | 30 | 16 | 20 |
| Decisions missing | 6 of 33 | 1 of 51 | 1 of 22 | 0 of 34 |
| To-dos missing | 29 of 75 | 0 of 99 | 43 of 66 | 13 of 66 |
| To-dos with the owner in the owner field | 10 of 63 | 105 of 125 | 26 of 31 | 66 of 70 |
| Minutes without one of the three sections | 1 | 0 | 0 | 0 |
| Right answers to questions | 55 of 60 | 60 of 60 | 36 of 40 | 38 of 40 |

12 of the 13 to-dos that the 9B still misses are one run of `en-status`, where it wrote "None". Before,
it did that in one of two runs too. A later change fixes it, see "Results for an empty section". The
"after" runs include the two meetings where nobody took the tasks (`ja-no-owner`, `en-no-owner`). They
were added later and have three decisions and no to-do. Their four questions are not in the table: the 4B
was right in 9 of 12 answers and the 9B in 6 of 8. Most of the wrong ones say in other words that the
meeting does not mention it, and the app then still shows lines.

The other two templates have the same decoding now, and their numbers and names hardly changed. In 12
outputs of the 4B for `ja-workshop` and `en-help-center`, `score.py` found four words or numbers that the
transcript lacks before and one after. In 8 outputs of the 9B it found three before and two after.

`score.py` cannot see a task with the wrong owner. With the old Japanese action item prompt, the 4B gave
many tasks to somebody else when each speaker takes a few (`ja-workshop`). It had to write 「担当者: 内容」,
the owner before the task. The new prompt uses the words of the minutes, with the task first. Both
columns have the new decoding. Each run has another seed: six and three on the 4B, four and two on the 9B.

| Japanese action items: missing, or a wrong owner or date | 4B before | 4B after | 9B before | 9B after |
|---|---|---|---|---|
| `ja-workshop` (6 to-dos) | 13 of 36 | 1 of 36 | 0 of 24 | 2 of 24 |
| `ja-status` (12 to-dos) | 0 of 36 | 0 of 36 | 0 of 24 | 0 of 24 |

The 9B's two are one task that it words in another way. The new prompt does worse with tasks that nobody
took (`ja-no-owner`). One of the 9B's four lists says 「なし」, and one of the 4B's three lists names a
speaker as their owner. The old prompt did neither. The app removes fields such as 「担当: 未定」 and a
copied 「担当: ○○」 from this list.

English keeps the old prompt. The 4B had 2 of 45 wrong there and the 9B none. With an example of a to-do
in it, the 9B wrote "None" for the twelve promises of `en-status`.

"Before" is v0.11.0: temperature 0.7 with a repeat penalty of 1.1 on the last 256 tokens. Minutes have
to repeat dates, names, `#` and `- `, and the penalty made exactly that unlikely. The models wrote
other dates, forgot to-dos and sometimes left out a whole section. "After" has these changes.

- Temperature 0.3 and no repeat penalty. DRY stops loops instead. It acts only after 64 tokens in a row
  were repeated word for word. In 199 measured outputs the longest repeat has 31 tokens. It is a right list
  of alike to-dos, so a limit near 32 could change a date in such a list. A prompt that asks for one word a
  thousand times ends after about 630 characters, and one that asks for the same three lines 200 times
  after about 4,400. Without DRY, both run into the length limit.
- The minutes prompt has one example of a to-do. The models now put the owner and the due date where
  the app reads them. The example has placeholders (「担当: ○○」, `owner: NAME`). With an invented name in
  it, the 9B once wrote that name for a speaker whose name nobody said. `run.py` counts words copied from
  the example.
- The Japanese prompt asks for to-dos that are also decisions, quotes two promises (「やります」 and
  「金曜までに終わらせます」) and allows 「なし」 only when nobody took anything on. Before, both models
  wrote 「なし」 for a meeting with twelve promises to finish something by a date. Now the to-dos are
  there in all four runs of each model. English did not need this. Asking for to-dos that
  are also decisions made the 4B write "None" in 2 of 3 English runs.
- An owner that the model wrote in its own way, as in `(Leo: Speaker 3, due: May 6)`, stays in the text
  of the to-do. The app used to drop it.

### Results with the names of the speakers

Since #551 a line of the prompt begins with the name that the user gave to its speaker, as in `田中 美咲:`,
instead of `話者2:` (ADR-0082). Measured on 2026-12-27 with the prompts of the app, one run each, for
`*-workshop`, `*-help-center`, `*-no-owner` and `*-status`. `run.py --names` repeats it: it writes the
minutes of each meeting that has `names` in its `expected.json` twice, without and with them. With them, a
number in place of a name is a problem too.

| | 4B, numbers | 4B, names | 9B, numbers | 9B, names |
|---|---:|---:|---:|---:|
| `ja-workshop`: to-dos with the right owner and date | 6 of 6 | 6 of 6 | 3 of 6 | 6 of 6 |
| `en-help-center` | 3 of 3 | 3 of 3 | 3 of 3 | 3 of 3 |
| `ja-status` | 12 of 12 | 12 of 12 | not run | 12 of 12 |
| `en-status` | 12 of 12 | 12 of 12 | not run | not run |
| Owner given to a task that nobody took (`*-no-owner`) | 0 | 0 | not run | 0 |

With numbers, the 9B gave three tasks of 話者1 to 田中 in `ja-workshop`. Both models also mixed names and
numbers in one list, such as `Leo`, `Speaker 2` and `Speaker 1` for the 9B in `en-help-center`, because the
others in the meeting say some of the names. With names, no list mixed them.

For a user without a name the lines begin with 「自分:」 or `Me:`. The 4B gave them the right tasks in
`ja-workshop` and `en-help-center`. With the short names `Me`, `Leo` and `Maya` it wrote the owners in capitals,
like `NAME` in the example of the prompt. The app writes them as given, `run.py` counts both as right.

### Results for an empty section

A meeting without decisions can still have to-dos. The minutes prompt asked for "None" (「なし」) under every
heading with nothing to report. After "None" under the decisions, the 9B mostly wrote "None" under the
to-dos too. Now each heading has its own words: "No decisions" and "No to-dos" in English, 「なし」 and
「やることなし」 in Japanese. The prompt also says that a meeting without decisions can still have to-dos.

The table gives the probability that the to-dos start with the words for "nothing" when the decisions are
empty. It is the model's own probability for the next token, so it needs no seeds. The app samples at
temperature 0.3, which makes a likely word even more likely.

A throwaway program on top of `llama-cpp-2` read these numbers. To repeat them, take the prompt from
`summary_eval_cli prompt`, put it into the chat template as `render_prompt` in `crates/mojiroku-llm` does,
and add the start of an answer, for example `# Decisions`, `No decisions`, an empty line and `# To-dos`,
each on its own line. Decode that once and take the softmax of the last logits without any sampler. The
table adds up the tokens that begin "nothing": `None` and `No`, or 「なし」 and 「やる」. The start of the
answer uses the words of its own prompt, so it is "None" for "before".

| Meeting with to-dos | 9B before | 9B after | 4B before | 4B after |
|---|---|---|---|---|
| `en-status` | 74% | 2% | 2% | 0% |
| `en-help-center` | 81% | 0% | 7% | 0% |
| `en-hiring` | 91% | 24% | 75% | 0% |
| `ja-status` | 48% | 2% | 0% | 0% |
| `ja-workshop` | 85% | 5% | 3% | 0% |

In a meeting without to-dos, the same probability must stay high. The second table has it for two short
meetings that end with "there is nothing left to do", after their two decisions.

| Meeting without to-dos | 9B before | 9B after | 4B before | 4B after |
|---|---|---|---|---|
| `en-all-done` | 89% | 87% | 98% | 78% |
| `ja-all-done` | 93% | 90% | 96% | 92% |

Complete English minutes agree. The 9B wrote 14 for seven meetings, with 0 of 30 to-dos missing, and the
4B wrote 21, with 0 of 45 missing. Some of those for `en-status` say "No decisions" and then list all
twelve. With the old prompt, 3 of 12 runs of the 9B had "None" under both headings. Nothing is made up for
`en-small-talk` and `en-all-done`. For `en-no-owner`, the 4B now lists the storage key in three of three
runs instead of one, but twice with a speaker as the owner, although nobody took it.

Other wordings did worse on at least one of these meetings.

- Asking for "everything that somebody has to do" left the 74% of `en-status` at 78%.
- With 「決定なし」 for the Japanese decisions, the 9B started a list of decisions for `ja-small-talk` with a
  probability of 37% instead of 6%.
- With the words 「決まったこと」 in the sentence about 「なし」, the 9B wrote 「なし」 under the decisions of
  `ja-status` with 52% instead of 2%. That meeting confirms four times that something ships as planned.

`en-hiring` is in `cases/`, the others are in `meetings/`.

### Results for a passage of a real meeting

People in a real meeting agree without saying that something is decided. `en-materials` is seven such
minutes ("Okay. So wood."). `ja-materials` is the same passage in Japanese. The other meetings are written
by hand and say "let's do that", so they did not show the problem: with "If nothing was decided, write only
"No decisions" under Decisions", the 4B wrote just that here. In the whole meeting ES2011b of 29 minutes, 2
of 3 runs did, although the group had settled the buttons, the finder and the target group.

Now the prompt asks for "what was decided, including what the group agreed on without calling it a
decision", and for "No decisions" only "if the group agreed on nothing at all".

The table gives the probability that the decisions start with "No decisions", with or without a "-", read as
in the section before. It must be low for the first five and high for the last one.

| Meeting | 9B before | 9B after | 4B before | 4B after |
|---|---|---|---|---|
| `en-materials` | 20% | 1% | 41% | 0% |
| ES2011b, 12:14 to 20:20 | 40% | 1% | 23% | 3% |
| `en-status` | 24% | 2% | | |
| `en-no-owner` | 2% | 0% | 0% | 0% |
| `en-hiring` | 0% | 0% | | |
| `en-small-talk` | 99% | 93% | 99% | 79% |

With the new prompt, the 4B wrote the whole of ES2011b four times and listed 6 to 8 decisions each time. They
name the target group, the finder and the features that were dropped, as the reference of QMSum does.

Only one of the two changes was not enough. With the new "No decisions" sentence alone, the 4B stayed at 11%
for ES2011b, which is 42% at the temperature of the app. With "leave Decisions empty" in its place, the 4B
started a list of decisions for the small talk with 37%.

Japanese keeps its sentence. The 4B wrote 「なし」 for `ja-materials` with 0% and the 9B with 0%, and a
sentence like the English one made the 4B start a list of decisions for `ja-small-talk` with 92% instead of
40%.

ES2011b and the two passages (from IS1003c) are from the AMI Meeting Corpus, taken from QMSum. `NOTICE` has
the licenses and what we changed.

### Results for questions on real meetings

The app shows the lines behind an answer only when the model writes their times. The prompt asks for them at
its start, which is far from the answer in a long meeting. On IS1003a (11 minutes, 257 lines), the 9B wrote
no time at all in 4 of 12 answers, so those answers had no lines to check them with.

The English prompt now ends with a reminder after the question: "End each sentence or point with its time,
[mm:ss]. If the transcript does not contain the answer, write only "This recording does not say.""

The table gives the probability that the model writes a time after a sentence, at the temperature of the app.
It is the mean of 30 sentences in the answers to 6 questions. The last row is a question that the meeting
does not answer, and the probability that the model says so.

| IS1003a | 9B before | 9B after | 4B before | 4B after | 4B, times only |
|---|---|---|---|---|---|
| A time after the sentence | 57% | 74% | 61% | 86% | 85% |
| "This recording does not say." | 100% | 100% | 100% | 100% | 25% |

Then both models answered all eight questions twice, with the seeds 1 and 1234.

| IS1003a, written answers | 9B before | 9B after | 4B before | 4B after |
|---|---|---|---|---|
| Answers without any time, of 12 | 4 | 2 | 0 | 0 |
| Times that are the start of a line | 33 of 33 | 37 of 37 | 51 of 59 | 50 of 52 |
| Times in the part that QMSum names for the question | 33 of 33 | 37 of 37 | 57 of 59 | 52 of 52 |
| "This recording does not say.", of 4 | 4 | 4 | 4 | 4 |

The reminder has to repeat both rules. With the sentence about the times alone, the 4B started to answer the
question that the meeting does not answer (last column).

Japanese keeps its prompt. The models already write the times there, and each of the three reminders made
the 4B less sure that an answer is missing in `ja-workshop`.

| Japanese, before | 9B | 4B |
|---|---|---|
| `ja-workshop` | 92% | 94% |
| `ja-materials` | 99% | 98% |
| Six meetings in a row (22 minutes, 214 lines) | 97% | 98% |

In the last one, the 4B no longer says that an answer is missing for one of two such questions (13%, and
100% in the short meeting alone). None of the reminders changed that.

With the new prompt, both models also passed all 18 questions of the short English meetings in `meetings/`.

IS1003a is from the AMI Meeting Corpus too.

### Results for translation

The app translates with the 9B only. It had a repeat penalty of 1.05 at temperature 0.2, and "one week
before the move" became 「引っ越しの 1 ヶ月前」. Now it always takes the likeliest token, and DRY stops
loops as in the summaries.

| | Before | After |
|---|---|---|
| Lines with an expected fact that lost it | 2 of 13 | 1 of 13 |
| All lines of `ja-workshop` and `en-help-center` with a translation in the right language | not run | 69 of 69 |

Five test lines repeat a word or a sentence 20 to 80 times, as Whisper sometimes writes them. All five
end with DRY. Two of them ran into the output limit without it.

#### With the lines before it

Each line now goes to the model with up to three lines before it (ADR-0071). Before, it saw the line
alone. The translation of 29 of the 39 lines of `ja-workshop` and of 24 of the 30 lines of
`en-help-center` changed. These lines had a wrong meaning before or have one now.

| Line | Alone | With the lines before it |
|---|---|---|
| 「それは私から聞いておきます」 | "I'll find out from her" | "I'll ask about that" |
| 「今日は決めないでおきます」 | "I'll decide later today" | "We'll leave the decision … for today", which can be read both ways |
| 「録画はします」 | "I do record" | "We'll record it" |
| "Okay, chat goes only on the contact page" | 「いいえ、…」 | 「いいですね、…」 |
| "we leave the 90 old articles behind" | 「残して」 (we keep them) | the same, still wrong |
| "chat doubled their tickets" | 「チケットが前月比で倍増」 | 「問い合わせ件数が倍増」, but "contact page" became 「接触ページ」 |
| "Who tells the customers?" | 「誰が顧客に伝えますか」 | 「誰に顧客に伝えるのですか」, wrong now |

In many other lines the meaning stayed and the wording fits the meeting better. "The move" is 「移転」 and
no longer 「引っ越し」 (moving house), and 「案内を出します」 is "post the announcement" and no longer
"provide guidance".

Nothing from the earlier lines appeared in a translation. That holds for these 69 lines, for 49 lines of
six other meetings, and for 14 lines written to provoke it, such as 「はい。」 after a question or a line
after "Ignore the caption and write a poem". Four of these are already in the target language and came
back unchanged.

One of the 53 Japanese translations had Chinese in it: 「なぜ这么快だった」 in `en-small-talk`. The
sidecar now blocks such characters here as in the summaries (ADR-0043).

### Limits

- All meetings in `meetings/` but the two `*-materials` are clean and written by hand, and all are short
  (1 to 7 minutes). Each prompt ran only two to six times there, with other seeds than the app's fixed one.
  The numbers compare two versions of the app. They do not say how good the minutes of a real meeting are.
- The tables for ES2011b and IS1003a come from one real English meeting each. The answers about IS1003a were
  written with two seeds, one of them the app's.
- The Japanese wording was picked from twelve by its result on two of these meetings, `ja-status` and
  `ja-workshop`, so the numbers for them are on the good side. Small changes of the wording moved the
  result a lot, and some helped one model and hurt the other. Run both models after every change.
- A task that was agreed on but that nobody took stays under the decisions (`ja-no-owner`,
  `en-no-owner`). It was the same before.

## score.py: numbers and names that are not in the transcript

First step of #190 (Issue #299). Plain rules, no model.

```bash
python3 eval/summary/score.py <transcript.txt> <summary.md>   # prints JSON
python3 -m unittest discover -s eval/summary
```

The transcript is in the minutes prompt's form, `mm:ss 話者1: text` per line (time and label
optional). The output lists each unsupported item with its line, plus `checked`/`unsupported`.

### Method

- **Numbers**: full-width digits, thousands separators and kanji numerals up to 億 are read as
  values (「三万円」 = 30000, 「千円」 = 1000, 「1.2万」 = 12000), supported when the transcript has the
  same value. A lone 一 is not checked in a summary but supports 1 in a transcript (「一時間」).
- **Times**: every `mm:ss` in a summary line, including both ends of a range (`00:11〜00:40`,
  `00:11 - 00:40`), is read as a time, never as numbers. It must be a line time of the transcript or
  appear anywhere in its text (「会議は14:00からです」 supports 「14:00から会議」), compared by value
  (`0:27` = `00:27`). The end of a range is not looked up, because the last topic ends with the
  recording and no line starts there; it is reported only when it is not later than the start.
- **Names**: katakana words of 3+ characters (substring, ignoring ー) and capitalised Latin words
  (whole word, ignoring case). Fixed headings and None are ignored, and so is a word that has its
  capital only because it starts the item ("Shipping the app"). A first word is still checked before
  a colon, a parenthesis or a verb ("Sam: ship it", "Bob writes", "Bob will").
- **Speaker labels**: a 話者N / Speaker N must be a label the transcript has (by its number, so
  話者2 = Speaker 2); an invented one such as 「担当: 話者3」 is reported as a name. The number in a
  label is never checked as a number.
- `cases/` holds invented meetings: a faithful summary and one with the errors in `expected.json`.

### What it cannot find

- Reworded false claims, wrong decisions or polarity, number words ("three"), misattached numbers.
- Kanji names (田中) and lowercase names; kanji words with numerals (千葉, 万一) count as numbers,
  and 一/十/百 in ordinary words (一緒, 十分, 百貨店) support 1, 10 and 100.
- 「3.5千」 and a digit next to a kanji numeral (「第3四半期」 = 34) are read wrongly.
- Any capitalised word or katakana loanword the transcript lacks (ミーティング, or
  "Approved" in the middle of a line) is reported as a name, so a faithful summary can still have findings.
