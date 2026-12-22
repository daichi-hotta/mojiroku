# eval/summary: numbers and names that are not in the transcript

First step of #190 (Issue #299). `score.py` lists the numbers, names and `mm:ss` times in a
summary that its transcript does not contain. Plain rules, standard library only, no model:
the same input always gives the same result.

```bash
python3 eval/summary/score.py <transcript.txt> <summary.md>   # prints JSON
python3 -m unittest discover -s eval/summary
```

The transcript is the minutes prompt's form, `mm:ss 話者1: text` per line (time and label
optional). The output has every unsupported item with its summary line, `checked` (items
looked at) and `unsupported` (items not found).

## Method

- **Numbers**: full-width digits and thousands separators are normalised, and kanji numerals
  up to 億 are read as values (「三万円」 = 「3万円」 = 30000). A number is supported when the
  same value appears anywhere in the transcript. A lone 一 and bare 万/億 are not numbers.
- **Times**: a `mm:ss` at the start of a bullet must be one of the transcript's line times.
- **Names**: katakana words of 3+ characters (found as a substring, ignoring ー) and Latin
  words that start with a capital letter (found as a whole word, ignoring case).
- Fixed headings (決まったこと / やること / 話の流れ, Decisions / To-dos / Flow), None and default
  speaker labels (話者N, Speaker N) are ignored.

`cases/` holds invented meetings, each with a faithful summary (no findings) and one with
planted errors listed in `expected.json` as `[line, kind, text]`.

## What it cannot find

- Reworded false claims, wrong owners named with kanji, wrong decisions, wrong polarity.
- Numbers written as English words ("three"), or a right number attached to the wrong thing.
- Kanji names (田中) and lowercase names; kanji words that contain numerals (一緒, 千葉) can
  count as numbers.
- A capitalised word the transcript only has in another form ("Finish" vs "finishes") is
  reported, so a faithful summary can still have findings.
