#!/usr/bin/env python3
"""Clean up invented dictations with the app's model, instructions and check (ADR-0065).

    cargo build --release -p mojiroku-llm
    cargo build --release -p mojiroku-core --example dictation_check_cli
    python3 eval/dictation/run.py /path/to/Qwen3.5-9B-Q4_K_M.gguf

Prints each text the app would type and what is wrong with it. A refused text is typed as it was
spoken, a word that the model left out is put back, and a correction can stay as it was spoken: all
three are safe but less clean. Exits with 1 if a text lost something, or if it kept a wrong word but
not the word that corrects it, because then the wrong word reads as meant.
"""

import argparse
import json
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).parent


def lines(command, inputs):
    text = "".join(json.dumps(i, ensure_ascii=False) + "\n" for i in inputs)
    done = subprocess.run(command, input=text, text=True, stdout=subprocess.PIPE, check=True)
    return [json.loads(line) for line in done.stdout.splitlines()]


def squeeze(text):
    """The app also removes spaces that the model adds."""
    return "".join(text.split())


def words(text):
    """The text without punctuation and capitals, which a refused text does not have."""
    return "".join(c for c in text.casefold() if c.isalnum() or c in "%¥$")


def judge(case, typed):
    """What the typed text lost, and which fillers it still has."""
    lost = [part for part in case["keep"] if words(part) not in words(typed)]
    if "mistake" in case:
        wrong, correction = case["mistake"]
        if wrong in typed and correction not in typed:
            lost.append(correction)
    # An English filler is a word of its own: the "um" of "summary" is none.
    edge = r"\b" if case["lang"] == "en" else ""
    left = [part for part in case["drop"] if re.search(edge + re.escape(part.strip()) + edge, typed, re.I)]
    return lost, left


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("model", type=Path)
    parser.add_argument("--target", type=Path, default=HERE.parents[1] / "target" / "release")
    parser.add_argument("--lang", choices=["ja", "en"], help="only this language")
    args = parser.parse_args()

    cases = json.loads((HERE / "cases.json").read_text(encoding="utf-8"))
    totals = {"cases": 0, "refused": 0, "put_back": 0, "lost": 0, "as_spoken": 0, "left": 0}
    for lang in [args.lang] if args.lang else ["ja", "en"]:
        chosen = [case for case in cases if case["lang"] == lang]
        started = time.time()
        command = [args.target / "mojiroku-llm", "--polish", args.model, lang, "--no-think"]
        answers = lines(command, [case["spoken"] for case in chosen])
        seconds = time.time() - started
        checked = lines(
            [args.target / "examples" / "dictation_check_cli"],
            [{"lang": lang, "spoken": c["spoken"], "cleaned": a.get("text", "")} for c, a in zip(chosen, answers)],
        )
        for case, answer, check in zip(chosen, answers, checked, strict=True):
            typed = check["typed"] or case["spoken"]
            refused = check["typed"] is None
            put_back = not refused and squeeze(typed) != squeeze(answer["text"])
            lost, left = judge(case, typed)
            totals["cases"] += 1
            totals["refused"] += refused
            totals["put_back"] += put_back
            totals["lost"] += bool(lost)
            totals["as_spoken"] += "mistake" in case and case["mistake"][0] in typed
            totals["left"] += bool(left)
            print(typed)
            if refused:
                print(f"    refused: {answer.get('text') or answer.get('error')}")
            if put_back:
                print(f"    put back what was missing in: {answer['text']}")
            if lost:
                print(f"    LOST: {lost}")
            if left:
                print(f"    left: {left}")
        print(f"-- {lang}: {len(chosen)} texts in {seconds:.0f} s with one model load\n")
    print(totals)
    return 1 if totals["lost"] else 0


if __name__ == "__main__":
    sys.exit(main())
