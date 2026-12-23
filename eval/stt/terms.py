"""Measure what registered terms (ADR-0059) change in a long recording; run inference serially."""

import argparse
from array import array
from collections.abc import Sequence
import json
import math
from pathlib import Path
import random
import subprocess
import sys

from download import CACHE
from metrics import score, tokens
from mixed import read_float_wav, write_float_wav
from run import ROOT, combined_text

RATE = 16_000
SPEECH_LEVEL = 0.07  # -23 dBFS for every clip, because some FLEURS clips are nearly silent
PAUSE_SECONDS = 0.8
QUIET_GAIN = 0.01  # -40 dB
NOISE_TO_SPEECH = 10 ** (-10 / 20)
VOICES_TO_SPEECH = 10 ** (5 / 20)
VARIANTS = {"none": "None", "own": "The list with the spoken terms", "other": "Only unrelated terms"}


def written(term: str, text: str, language: str) -> bool:
    """Whether the text has the term, ignoring what the error rate ignores too."""
    wanted, actual = tokens(term, language), tokens(text, language)
    return any(actual[i:i + len(wanted)] == wanted for i in range(len(actual) - len(wanted) + 1))


def choose(records: list[dict], lists: list[list[str]], language: str) -> list[list[dict]]:
    """For each list, the first recording of every sentence that has its terms and no other ones."""
    chosen, sentences = [[] for _ in lists], set()
    for record in records:
        if record["language"] != language or record["sentence_id"] in sentences:
            continue
        found = [i for i, terms in enumerate(lists)
                 if any(written(term, record["reference"], language) for term in terms)]
        if len(found) == 1:
            chosen[found[0]].append(record)
            sentences.add(record["sentence_id"])
    return chosen


def count(reference: str, text: str, terms: list[str], language: str) -> dict:
    """Terms that were spoken and written, and those written without being spoken."""
    spoken = [term for term in terms if written(term, reference, language)]
    return {
        "spoken": spoken,
        "right": [term for term in spoken if written(term, text, language)],
        "false": [term for term in terms if term not in spoken and written(term, text, language)],
        "full_stops": text.count("。") + text.count("."),
    }


def level(samples: Sequence[float]) -> float:
    return math.sqrt(sum(s * s for s in samples) / len(samples))


def join(clips: list[array]) -> array:
    """One recording of all clips, equally loud, with a pause after each."""
    joined = array("f")
    for clip in clips:
        gain = min(SPEECH_LEVEL / level(clip), 0.99 / max(map(abs, clip)))
        joined.extend(array("f", (s * gain for s in clip)))
        joined.extend(array("f", [0.0]) * int(RATE * PAUSE_SECONDS))
    return joined


def quiet(samples: array, rng: random.Random) -> array:
    """The recording 40 dB lower, with white noise 10 dB below the speech."""
    noise = level(samples) * QUIET_GAIN * NOISE_TO_SPEECH
    return array("f", (s * QUIET_GAIN + rng.gauss(0, noise) for s in samples))


def voices(samples: array, others: list[array]) -> array:
    """The recording under other people who talk at the same time, 5 dB louder in total."""
    mixed = [sum(other[i % len(other)] for other in others) for i in range(len(samples))]
    gain = level(samples) * VOICES_TO_SPEECH / level(mixed)
    total = [s + m * gain for s, m in zip(samples, mixed)]
    # Float audio over 1.0 is cut off later, so lower all of it instead.
    peak = max(1.0, *(abs(t) for t in total))
    return array("f", (t / peak for t in total))


def transcribe(args: argparse.Namespace, audio: Path, terms: Path | None) -> str:
    done = subprocess.run(
        [str(args.binary), str(audio), str(args.models), args.language, "greedy", "--json",
         *(["--terms", str(terms)] if terms else [])],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True, timeout=1800)
    if "stt vad: filtering failed" in done.stderr or "stt vad: failed" in done.stderr:
        raise ValueError(f"VAD fell back to raw audio for {audio}")
    if terms:
        size = len(terms.read_text(encoding="utf-8").splitlines())
        if f"stt terms: using {size} of {size} terms" not in done.stderr:
            raise ValueError(f"Whisper did not get every term of {terms}")
    return combined_text(json.loads(done.stdout)["transcript"]["segments"], args.language)


def table(rows: list[dict]) -> str:
    lines = ["| Terms given to Whisper | Spoken terms written right | Terms nobody said | Error rate |"
             " Full stops |", "|---|---:|---:|---:|---:|"]
    for variant, name in VARIANTS.items():
        group = [row for row in rows if row["variant"] == variant]
        right, spoken, false = (sum(len(row[key]) for row in group) for key in ("right", "spoken", "false"))
        rate = sum(row["errors"] for row in group) / sum(row["reference_units"] for row in group)
        lines.append(f"| {name} | {right} of {spoken} | {false} | {rate:.1%} |"
                     f" {sum(row['full_stops'] for row in group)} |")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("language", choices=("ja", "en"))
    parser.add_argument("--audio", choices=("clean", "quiet", "voices"), default="clean")
    parser.add_argument("--manifest", type=Path, default=CACHE / "fleurs-test-647.json")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/examples/transcribe_cli")
    parser.add_argument("--models", type=Path, required=True, help="existing app model cache")
    parser.add_argument("--output", type=Path, required=True, help="new directory for the results")
    args = parser.parse_args()
    language = args.language
    lists = json.loads(Path(__file__).with_name("terms.json").read_text(encoding="utf-8"))[language]
    records = json.loads(args.manifest.read_text(encoding="utf-8"))["records"]
    every_term = [term for terms in lists for term in terms]
    background = [record for record in records if record["language"] == language
                  and not any(written(term, record["reference"], language) for term in every_term)]
    args.output.mkdir(parents=True)
    files = [args.output / f"list-{i}.txt" for i in range(len(lists))]
    for file, terms in zip(files, lists):
        file.write_text("\n".join(terms) + "\n", encoding="utf-8")

    def clip(record: dict) -> array:
        return array("f", read_float_wav(args.manifest.parent / record["audio"]))

    rows = []
    for i, group in enumerate(choose(records, lists, language)):
        rng = random.Random(i)
        samples = join([clip(record) for record in group])
        if args.audio == "quiet":
            samples = quiet(samples, rng)
        elif args.audio == "voices":
            others = rng.sample(background, 3 * len(group))
            samples = voices(samples, [join([clip(record) for record in others[n::3]]) for n in range(3)])
        audio = args.output / f"recording-{i}.wav"
        write_float_wav(audio, samples.tobytes())
        reference = ("" if language == "ja" else " ").join(record["reference"] for record in group)
        for variant, given in (("none", None), ("own", files[i]), ("other", files[1 - i])):
            text = transcribe(args, audio, given)
            row = {"variant": variant, "recording": audio.name, "seconds": len(samples) / RATE,
                   "reference": reference, "text": text, **count(reference, text, every_term, language),
                   **score(reference, text, language)}
            rows.append(row)
            print(f"{audio.name} {variant}: {len(row['right'])} of {len(row['spoken'])}, "
                  f"{len(row['false'])} false", file=sys.stderr, flush=True)
    (args.output / "rows.json").write_text(
        json.dumps(rows, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(table(rows))


if __name__ == "__main__":
    main()
