"""Count the transcript lines that get the right speaker (ADR-0067).

Each line gets the speaker whose turns together overlap it longest, as in `merge.rs`, and is compared
with the person who speaks most of it in the reference. Somebody who only touches the line does not
count, unless they cover half of it or speak more than 1.5 times as long in it as everybody else. Until
ADR-0083 the longest single turn decided. Prints numbers only.

  MOJIROKU_DEBUG_TURNS=turns.json target/release/examples/diarize_cli AUDIO MODELS
  python3 eval/diarization/score_lines.py --reference ref.json --lines lines.json --turns turns.json

ref.json: [[start_seconds, end_seconds, "person"], ...]. lines.json: [[start_seconds, end_seconds], ...].
"""
import argparse
from collections import Counter
from itertools import permutations
import json
from pathlib import Path


def overlap(a, b):
    return max(0, min(a[1], b[1]) - max(a[0], b[0]))


def speaking_times(line, turns, edge=0.5):
    """How long each label speaks in the line, without those who only touch it (`turns_inside` in `merge.rs`)."""
    def times(turns):
        total = Counter()
        for turn in turns:
            if shared := overlap(line, turn):
                total[turn[2]] += shared
        return total

    everybody = times(turns)

    def inside(turn):
        shared = overlap(line, turn)
        return shared and (everybody[turn[2]] >= edge or shared * 2 >= turn[1] - turn[0] or shared * 2 >= line[1] - line[0])

    left = times(filter(inside, turns))
    # Not when somebody who only touches the line speaks clearly longer in it than the others.
    if max(left.values(), default=0) * 1.5 < max(everybody.values(), default=0):
        return everybody
    return left


def score(reference, lines, turns):
    """Return the number of lines per outcome, with the best pairing of labels and people."""
    pairs = Counter()
    for line in lines:
        said = Counter()
        for interval in reference:
            if shared := overlap(line, interval):
                said[interval[2]] += shared
        if not said:
            continue  # Nobody speaks here in the reference.
        turned = speaking_times(line, turns)
        label = turned.most_common(1)[0][0] if turned else None
        pairs[said.most_common(1)[0][0], label] += 1
    people = sorted({person for person, _ in pairs})
    labels = sorted({label for _, label in pairs if label is not None})
    labels += [None] * max(0, len(people) - len(labels))
    right = max((sum(pairs[p, l] for p, l in zip(people, chosen) if l is not None)
                 for chosen in permutations(labels, len(people))), default=0)
    none = sum(n for (_, label), n in pairs.items() if label is None)
    return {"right": right, "wrong": sum(pairs.values()) - right - none, "none": none}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("reference", "lines", "turns"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    args = parser.parse_args()
    reference, lines, turns = (json.loads(p.read_text()) for p in (args.reference, args.lines, args.turns))
    turns = [(t["start_ms"] / 1000, t["end_ms"] / 1000, t["speaker_id"]) for t in turns]
    result = score(reference, lines, turns)
    result["speakers"] = [len({t[2] for t in turns}), len({r[2] for r in reference})]
    print(json.dumps(result))


if __name__ == "__main__":
    main()
