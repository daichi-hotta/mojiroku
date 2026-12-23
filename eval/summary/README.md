# eval/summary: numbers and names that are not in the transcript

First step of #190 (Issue #299). `score.py` lists the numbers, names and `mm:ss` times in a
summary that its transcript does not contain. Plain rules, standard library only, no model.

```bash
python3 eval/summary/score.py <transcript.txt> <summary.md>   # prints JSON
python3 -m unittest discover -s eval/summary
```

The transcript is in the minutes prompt's form, `mm:ss 話者1: text` per line (time and label
optional). The output lists each unsupported item with its line, plus `checked`/`unsupported`.

## Method

- **Numbers**: full-width digits, thousands separators and kanji numerals up to 億 are read as
  values (「三万円」 = 30000, 「千円」 = 1000, 「1.2万」 = 12000), supported when the transcript has the
  same value. A lone 一 is not checked in a summary but supports 1 in a transcript (「一時間」).
- **Times**: every `mm:ss` in a summary line, including both ends of a range (`00:11〜00:40`,
  `00:11 - 00:40`), is read as a time, never as numbers. It must be a line time of the transcript or
  appear anywhere in its text (「会議は14:00からです」 supports 「14:00から会議」), compared by value
  (`0:27` = `00:27`). The end of a range is not looked up, because the last topic ends with the
  recording and no line starts there; it is reported only when it is not later than the start.
- **Names**: katakana words of 3+ characters (substring, ignoring ー) and capitalised Latin words
  (whole word, ignoring case). Fixed headings and None are ignored.
- **Speaker labels**: a 話者N / Speaker N must be a label the transcript has (by its number, so
  話者2 = Speaker 2); an invented one such as 「担当: 話者3」 is reported as a name. The number in a
  label is never checked as a number.
- `cases/` holds invented meetings: a faithful summary and one with the errors in `expected.json`.

## What it cannot find

- Reworded false claims, wrong decisions or polarity, number words ("three"), misattached numbers.
- Kanji names (田中) and lowercase names; kanji words with numerals (千葉, 万一) count as numbers,
  and 一/十/百 in ordinary words (一緒, 十分, 百貨店) support 1, 10 and 100.
- 「3.5千」 and a digit next to a kanji numeral (「第3四半期」 = 34) are read wrongly.
- Any capitalised word or katakana loanword the transcript lacks (Agreed, ミーティング, or
  "Finish" vs "finishes") is reported as a name, so a faithful summary can still have findings.
