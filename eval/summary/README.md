# eval/summary: numbers and names that are not in the transcript

First step of #190 (Issue #299). `score.py` lists the numbers, names and `mm:ss` times in a
summary that its transcript does not contain. Plain rules, standard library only, no model.

```bash
python3 eval/summary/score.py <transcript.txt> <summary.md>   # prints JSON
python3 -m unittest discover -s eval/summary
```

The transcript is in the minutes prompt's form, `mm:ss 話者1: text` per line (time and label optional).
The output lists each unsupported item with its summary line, plus `checked` and `unsupported` counts.

## Method

- **Numbers**: full-width digits and thousands separators are normalised, and kanji numerals
  up to 億 are read as values (「三万円」 = 30000, 「千円」 = 1000, 「1.2万」 = 12000). A number is
  supported when the same value appears anywhere in the transcript. A lone 一 is not checked in
  a summary but supports 1 in a transcript (「一時間」); a bare 万/億 is not a number.
- **Times**: a `mm:ss` at the start of a bullet must be one of the transcript's line times.
- **Names**: katakana words of 3+ characters (found as a substring, ignoring ー) and Latin
  words that start with a capital letter (found as a whole word, ignoring case).
- Fixed headings (決まったこと / やること / 話の流れ, Decisions / To-dos / Flow), None and default
  speaker labels (話者N, Speaker N) are ignored.
- `cases/` holds invented meetings: a faithful summary and one with the errors in `expected.json`.

## What it cannot find

- Reworded false claims, wrong owners named with kanji, wrong decisions, wrong polarity.
- Numbers written as English words ("three"), or a right number attached to the wrong thing.
- Kanji names (田中) and lowercase names; kanji words with numerals (千葉) count as numbers.
- Any capitalised word or katakana loanword the transcript lacks (Agreed, ミーティング, or
  "Finish" vs "finishes") is reported as a name, so a faithful summary can still have findings.
