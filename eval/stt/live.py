"""Make a two-sided conversation and score the captions shown while it was recorded (Issue #472)."""

import argparse
from array import array
from difflib import SequenceMatcher
import json
from pathlib import Path
import random

from download import CACHE
from lost import LOST, closest
from metrics import edit_distance, tokens
from mixed import read_float_wav, write_float_wav

RATE = 16_000
SIDES = ("mic", "system")
LEVEL = 0.06  # RMS of a voice near its microphone, about -24 dBFS
ROOM = 0.0008  # noise of the microphone, about -62 dBFS


def speech(path: Path) -> array:
    """A clip at the same level as the others, without its silent start."""
    pcm = array("f", read_float_wav(path))
    loud = max(map(abs, pcm)) / 100
    pcm = pcm[next(i for i, x in enumerate(pcm) if abs(x) > loud):]
    blocks = sorted(sum(x * x for x in pcm[i:i + 1600]) / 1600 for i in range(0, len(pcm), 1600))
    voiced = blocks[len(blocks) // 2:]
    gain = LEVEL / (sum(voiced) / len(voiced)) ** 0.5
    return array("f", (x * gain for x in pcm))


def turns(lengths: list[float], rng: random.Random) -> list[tuple[str, float]]:
    """Who begins when. On average one turn in five begins before the other side has finished."""
    side, end, free, out = rng.choice(SIDES), 0.5, dict.fromkeys(SIDES, 0.0), []
    for length in lengths:
        gap = -rng.uniform(1, 2.5) if out and rng.random() < 0.25 else rng.uniform(0.3, 1.5)
        start = max(end + gap, free[side] + 0.3, 0.5)
        out.append((side, start))
        end = free[side] = start + length
        if rng.random() < 0.75:
            side = SIDES[side == "mic"]
    return out


def leak(system: array, level_db: float) -> array:
    """The other side as the microphone hears it from the speakers: later, duller and quieter."""
    gain, low, delay = 10 ** (level_db / 20), 0.0, RATE * 30 // 1000
    out = array("f", bytes(4 * delay))
    for x in system[:-delay]:
        low += 0.6 * (x - low)
        out.append(low * gain)
    return out


def build(args: argparse.Namespace) -> None:
    rng = random.Random(args.seed)
    records = json.loads(args.manifest.read_text(encoding="utf-8"))["records"]
    # A sentence read by two people would hide that one of them was lost.
    sentences = {}
    for record in records:
        if record["language"] == args.language:
            sentences.setdefault(record["sentence_id"], record)
    chosen = rng.sample(list(sentences.values()), args.turns)
    clips = [speech(args.manifest.parent / record["audio"]) for record in chosen]
    said = [{"side": side, "start": start, "end": start + len(clip) / RATE, "text": record["reference"]}
            for record, clip, (side, start) in zip(chosen, clips, turns([len(c) / RATE for c in clips], rng))]
    # The last words need time to appear.
    size = int((max(s["end"] for s in said) + 8) * RATE)
    tracks = {side: array("f", bytes(4 * size)) for side in SIDES}
    for clip, line in zip(clips, said):
        begin = int(line["start"] * RATE)
        tracks[line["side"]][begin:begin + len(clip)] = clip
    heard = leak(tracks["system"], args.leak) if args.leak is not None else array("f", bytes(4 * size))
    tracks["mic"] = array("f", (a + b + rng.gauss(0, ROOM) for a, b in zip(tracks["mic"], heard)))
    args.output.mkdir(parents=True)
    for side, pcm in tracks.items():
        write_float_wav(args.output / f"{side}.wav", pcm.tobytes())
    (args.output / "said.json").write_text(
        json.dumps({"language": args.language, "said": said}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def states(snapshots: list[dict]) -> list[tuple[float, list[dict]]]:
    """All lines so far at each moment: a snapshot has only the last 80."""
    final, out = {}, []
    for snapshot in snapshots:
        lines = {line["id"]: line for line in snapshot["lines"]}
        final |= {i: line for i, line in lines.items() if line["committed"]}
        now = sorted((final | lines).values(), key=lambda line: (line.get("start_ms", 0), line["id"]))
        out.append((snapshot["ms"] / 1000, now))
    return out


def waits(spoken: list[tuple[str, float]], shown: list[tuple[float, list[str]]]) -> list[float]:
    """Seconds from a word (a letter in Japanese) to the first moment when it was on the screen."""
    first = {}
    for now, text in shown:
        # Words of both sides are not in the order of their times when the sides overlap.
        so_far = [i for i, (_, at) in enumerate(spoken) if at <= now]
        words = [spoken[i][0] for i in so_far]
        for block in SequenceMatcher(None, words, text, autojunk=False).get_matching_blocks():
            if block.size > 1:
                for i in so_far[block.a:block.a + block.size]:
                    first.setdefault(i, now - spoken[i][1])
    return list(first.values())


def result(conversation: dict, snapshots: list[dict]) -> dict:
    language, said = conversation["language"], conversation["said"]
    history = states(snapshots)
    # Before #472 the tracks were mixed, so there is one text for both sides.
    split = any("track" in line for _, lines in history for line in lines)
    late, lost, by_side = [], 0, {}
    for side in SIDES if split else (None,):
        clips = sorted((s for s in said if side in (None, s["side"])), key=lambda s: s["start"])
        words = [(word, clip["start"] + (clip["end"] - clip["start"]) * (i + 1) / len(units))
                 for clip in clips for units in [tokens(clip["text"], language)] for i, word in enumerate(units)]
        shown = [(now, tokens(" ".join(line["text"] for line in lines if line.get("track") == side), language))
                 for now, lines in history]
        late += waits(words, shown)
        text = shown[-1][1] if shown else []
        lost += sum(closest(tokens(clip["text"], language), text) > LOST for clip in clips)
        by_side[side or "both"] = (edit_distance([word for word, _ in words], text), len(words))
    late.sort()
    errors, units = (sum(column) for column in zip(*by_side.values()))
    return {
        "error_rate": errors / units, "sides": {side: e / max(1, n) for side, (e, n) in by_side.items()},
        "lost": lost, "clips": len(said),
        # The wait counts only the words that did appear; None when there are none.
        "appeared": len(late) / units, "wait": (sum(late) / len(late), late[len(late) * 9 // 10], late[-1]) if late else None,
    }


def translated(run: dict) -> tuple[list[float], int]:
    """Seconds from each final text of a caption to its translation, and how many captions there are."""
    history = states(run["snapshots"])
    captions = {(line["id"], line["text"]) for line in (history[-1][1] if history else [])}
    times = {(t["id"], t["text"]): t["ms"] for t in run["translations"]}
    return sorted(times[c] / 1000 for c in captions if times.get(c) is not None), len(captions)


def score(args: argparse.Namespace) -> None:
    for path in args.runs:
        run = json.loads(path.read_text(encoding="utf-8"))
        conversation = json.loads((args.conversation / "said.json").read_text(encoding="utf-8"))
        r = result(conversation, run["snapshots"])
        sides = ", ".join(f"{side} {rate:.1%}" for side, rate in r["sides"].items())
        wait = ""
        if r["wait"]:
            wait = ", after {:.1f} s (90% within {:.1f} s, at most {:.1f} s)".format(*r["wait"])
        print(f"{path.stem}: error rate {r['error_rate']:.1%} ({sides}), {r['lost']} of {r['clips']} sentences lost, "
              f"{r['appeared']:.0%} of the words appeared{wait}")
        if run.get("translations") is not None:
            print(f"  translations: {translation_score(run)}")


def translation_score(run: dict) -> str:
    if run.get("turns") is None:
        return "not scored, the run is from before ADR-0080 and does not tell which text was translated"
    late, captions = translated(run)
    after = f", after {sum(late) / len(late):.1f} s (90% within {late[len(late) * 9 // 10]:.1f} s)" if late else ""
    turns = [turn["ms"] / 1000 for turn in run["turns"]]
    long = f" of {sum(turns) / len(turns):.1f} s on average, {max(turns):.1f} s at most" if turns else ""
    failed = sum(turn.get("failed", False) for turn in run["turns"])
    return f"{len(late)} of {captions} captions{after}, {len(turns)} turns{long}, {failed} failed"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    make = commands.add_parser("build", help="write mic.wav, system.wav and said.json")
    make.add_argument("language", choices=("ja", "en"))
    make.add_argument("output", type=Path, help="new directory")
    make.add_argument("--manifest", type=Path, default=CACHE / "fleurs-test-20.json")
    make.add_argument("--turns", type=int, default=16)
    make.add_argument("--seed", type=int, default=1)
    make.add_argument("--leak", type=float, help="the other side in the microphone, in dB; none with headphones")
    make.set_defaults(run=build)
    rate = commands.add_parser("score", help="compare the captions of runs with what was said")
    rate.add_argument("conversation", type=Path)
    rate.add_argument("runs", type=Path, nargs="+")
    rate.set_defaults(run=score)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
