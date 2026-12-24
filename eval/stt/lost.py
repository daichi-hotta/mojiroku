"""Count the sentences and the punctuation missing from the transcript of a long recording (Issue #448)."""

import argparse
from array import array
import json
from pathlib import Path
import sys

from download import CACHE
from metrics import score, tokens
from mixed import read_float_wav, write_float_wav
from run import ROOT
from terms import join, transcribe

SENTENCES = 20  # 3 to 5 minutes
MARKS = {"ja": "。、", "en": ".,"}
LOST = 0.5  # a sentence that Whisper only misheard has a lower error rate


def closest(sentence: list[str], text: list[str]) -> float:
    """The error rate of a sentence against the part of the text that fits it best."""
    previous = [0] * (len(text) + 1)
    for i, expected in enumerate(sentence, 1):
        current = [i]
        for j, actual in enumerate(text, 1):
            current.append(min(current[-1] + 1, previous[j] + 1, previous[j - 1] + (expected != actual)))
        previous = current
    return min(previous) / len(sentence)


def groups(records: list[dict], language: str) -> list[list[dict]]:
    """The first recording of every sentence, in full groups."""
    sentences = {}
    for record in records:
        if record["language"] == language:
            sentences.setdefault(record["sentence_id"], record)
    chosen = list(sentences.values())
    return [chosen[i:i + SENTENCES] for i in range(0, len(chosen) - SENTENCES + 1, SENTENCES)]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("language", choices=("ja", "en"))
    parser.add_argument("--manifest", type=Path, default=CACHE / "fleurs-test-647.json")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/examples/transcribe_cli")
    parser.add_argument("--models", type=Path, required=True, help="existing app model cache")
    parser.add_argument("--recordings", type=int, help="stop after this many")
    parser.add_argument("--output", type=Path, required=True, help="new directory for the results")
    args = parser.parse_args()
    records = json.loads(args.manifest.read_text(encoding="utf-8"))["records"]
    args.output.mkdir(parents=True)
    rows = []
    for i, group in enumerate(groups(records, args.language)[:args.recordings]):
        audio = args.output / f"recording-{i:02}.wav"
        clips = [array("f", read_float_wav(args.manifest.parent / record["audio"])) for record in group]
        write_float_wav(audio, join(clips).tobytes())
        text = transcribe(args, audio, None)
        said = [record["reference"] for record in group]
        written = tokens(text, args.language)
        lost = [s for s in said if closest(tokens(s, args.language), written) > LOST]
        reference = ("" if args.language == "ja" else " ").join(said)
        rows.append({"recording": audio.name, "text": text, "lost": lost,
                     "marks": {mark: [text.count(mark), reference.count(mark)] for mark in MARKS[args.language]},
                     **score(reference, text, args.language)})
        print(f"{audio.name}: {len(lost)} of {len(group)} lost", file=sys.stderr, flush=True)
    (args.output / "rows.json").write_text(
        json.dumps(rows, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    rate = sum(row["errors"] for row in rows) / sum(row["reference_units"] for row in rows)
    print(f"{sum(len(row['lost']) for row in rows)} of {len(rows) * SENTENCES} sentences lost, error rate {rate:.1%}")
    for mark in MARKS[args.language]:
        written, said = (sum(row["marks"][mark][i] for row in rows) for i in range(2))
        print(f"{mark} {written} in the transcripts, {said} in the reference")


if __name__ == "__main__":
    main()
