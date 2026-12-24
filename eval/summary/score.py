"""Find numbers and names in a summary that its transcript does not contain (Issue #299).

Usage: python3 eval/summary/score.py <transcript.txt> <summary.md>  (limits: README.md)
"""
import json
import re
import sys
import unicodedata
from decimal import Decimal

DIGITS = {c: i for i, c in enumerate("〇一二三四五六七八九")}
SMALL = {"十": 10, "百": 100, "千": 1000}
LARGE = {"万": 10_000, "億": 100_000_000}
NUMBER = re.compile(r"[0-9]+\.[0-9]+[万億]?|[0-9〇一二三四五六七八九十百千万億]+")
KATAKANA = re.compile(r"[ァ-ヺー]{3,}")
LATIN = re.compile(r"(?<![A-Za-z])[A-Z][A-Za-z]+(?![A-Za-z])")
LINE_TIME = re.compile(r"^\s*[\[*]*(\d{1,3}:\d{2})[\]*]*:?\s+")
TIME = re.compile(r"(?<!\d)(\d{1,3}):(\d{2})(?!\d)")
# "- 01:20 Article count": a capital that only starts the item. It can still be a name before a
# colon, a parenthesis or a verb: "Sam: ship it", "Kim (Speaker 2)", "Bob writes", "Bob will".
FIRST_WORD = re.compile(r"^[\s*:\-–]*[A-Z][a-z]+(?!\w|\**:|\**\s+(?:\(|(?:will|to|and|[a-z]+s)\b))")
CLOCK = r"(?<!\d)\d{1,3}:\d{2}(?!\d)"
RANGE = re.compile(rf"({CLOCK})\s*[〜~\-–]\s*({CLOCK})")
BULLET = re.compile(r"^\s*(?:[-*・]|\d+[.)]\s)\s*")
SPEAKER = re.compile(r"(?:話者|Speaker ?)(\d+)")
HEADINGS = {"決まったこと", "やること", "話の流れ", "Decisions", "To-dos", "Flow"}
IGNORED_WORDS = {"decisions", "to", "dos", "flow", "none", "no", "speaker", "you"}


def normalise(text):
    """Full-width to ASCII; thousands separators and the spaces in 「5 万円」 or 「話者 2」 dropped."""
    text = unicodedata.normalize("NFKC", text)
    text = re.sub(r"(?<=\d) +(?=[万億])|(?<=話者) +(?=\d)", "", text)
    return re.sub(r"(?<=\d),(?=\d{3}(?!\d))", "", text)


def to_number(token):
    """`3万` / `三万` / `1.2万` -> "12000"; `0.4` stays as is. None for a bare 万 or 億."""
    if "." in token:
        v = Decimal(token.rstrip("万億")) * LARGE.get(token[-1], 1)
        return format(v.normalize(), "f")
    if not any(c.isdigit() or c in DIGITS or c in SMALL for c in token):
        return None
    total = section = num = 0
    for c in token:
        if c.isdigit() or c in DIGITS:
            num = num * 10 + (int(c) if c.isdigit() else DIGITS[c])
        elif c in SMALL:
            section += (num or 1) * SMALL[c]
            num = 0
        else:
            total += (section + num or 1) * LARGE[c]
            section = num = 0
    return str(total + section + num)


def time_value(text):
    """`0:27` and `00:27` -> (0, 27)."""
    m = TIME.fullmatch(text)
    return int(m.group(1)), int(m.group(2))


def numbers(text):
    return [(m.group(), v) for m in NUMBER.finditer(text) if (v := to_number(m.group()))]


def fold(word):
    return word.replace("ー", "").lower()


def read_transcript(text):
    times, nums, body = set(), set(), []
    text = normalise(text)
    speakers = {int(n) for n in SPEAKER.findall(text)}
    for line in text.splitlines():
        if m := LINE_TIME.match(line):
            times.add(time_value(m.group(1)))
            line = line[m.end():]
        body.append(line)
        times.update(time_value(m.group()) for m in TIME.finditer(line))
        nums.update(v for _, v in numbers(SPEAKER.sub("", line)))
    joined = fold("\n".join(body))
    return times, nums, speakers, joined, set(re.findall(r"[a-z]+", joined))


def score(transcript, summary):
    times, nums, speakers, folded, words = read_transcript(transcript)
    findings, checked = [], 0
    for no, raw in enumerate(normalise(summary).splitlines(), 1):
        line = raw.strip().strip("#").strip().strip("*").strip().rstrip(":")
        if line in HEADINGS:
            continue
        line = BULLET.sub("", raw, count=1)
        items = []
        for m in RANGE.finditer(line):
            start, end = time_value(m.group(1)), time_value(m.group(2))
            items += [("time", m.group(1), start in times), ("time", m.group(2), end > start)]
        line = RANGE.sub(" ", line)
        items += [("time", m.group(), time_value(m.group()) in times) for m in TIME.finditer(line)]
        line = TIME.sub(" ", line)
        items += [("name", m.group(), int(m.group(1)) in speakers)
                  for m in SPEAKER.finditer(line)]
        line = SPEAKER.sub(" ", line)
        items += [("number", t, v in nums) for t, v in numbers(line) if t != "一"]
        items += [("name", w, fold(w) in folded) for w in KATAKANA.findall(line)]
        line = FIRST_WORD.sub(" ", line)
        items += [("name", w, w.lower() in words)
                  for w in LATIN.findall(line) if w.lower() not in IGNORED_WORDS]
        checked += len(items)
        findings += [{"line": no, "kind": k, "text": t} for k, t, ok in items if not ok]
    return {"checked": checked, "unsupported": len(findings), "findings": findings}


def main(argv):
    if len(argv) != 3:
        sys.exit(__doc__)
    with open(argv[1], encoding="utf-8") as t, open(argv[2], encoding="utf-8") as s:
        result = score(t.read(), s.read())
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main(sys.argv)
