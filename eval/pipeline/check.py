"""Run the real transcription, speaker separation and summary path on short public clips.

CI uses this for native changes (Issue #171). It fails when the pipeline returns no text,
when segment times go backwards, when digital silence produces text (ADR-0031), when the error
rate goes over the limit given on the command line, when a list of terms does not reach Whisper
(ADR-0059), or when the summary sidecar does not finish.
Python 3.10+, standard library only.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import time
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "stt"))
from metrics import score  # noqa: E402

RATE = 16_000
GAP_SECONDS = 1.0
SILENCE_SECONDS = 30.0
MAX_TOTAL_SECONDS = 120.0
MIN_SECONDS = 30.5
# Terms given to Whisper before every window (ADR-0059).
TERMS = ["文字録", "議事録", "Mojiroku", "Whisper"]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_pcm(path: Path) -> bytes:
    """Return 16-bit PCM. FLEURS stores 32-bit float WAV, which the wave module cannot read."""
    data = path.read_bytes()
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise SystemExit(f"{path}: not a WAV file")
    fmt = samples = None
    pos = 12
    while pos + 8 <= len(data):
        chunk, size = data[pos:pos + 4], struct.unpack_from("<I", data, pos + 4)[0]
        body = data[pos + 8:pos + 8 + size]
        if chunk == b"fmt ":
            fmt = struct.unpack_from("<HHIIHH", body)
        elif chunk == b"data":
            samples = body
        pos += 8 + size + (size & 1)
    if fmt is None or samples is None:
        raise SystemExit(f"{path}: no fmt or data chunk")
    tag, channels, rate, _, _, bits = fmt
    if channels != 1 or rate != RATE:
        raise SystemExit(f"{path}: expected 16 kHz mono, got {channels} ch at {rate} Hz")
    if (tag, bits) == (1, 16):
        return samples
    if (tag, bits) == (3, 32):
        floats = struct.unpack(f"<{len(samples) // 4}f", samples[:len(samples) // 4 * 4])
        ints = [max(-32768, min(32767, round(v * 32767))) for v in floats]
        return struct.pack(f"<{len(ints)}h", *ints)
    raise SystemExit(f"{path}: unsupported WAV format {tag} with {bits} bits")


def write_wav(path: Path, pcm: bytes) -> None:
    with wave.open(str(path), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(pcm)


def join_clips(records: list[dict], cache: Path, dest: Path) -> float:
    """Concatenate clips of different speakers with a short pause; return seconds."""
    gap = b"\0\0" * int(RATE * GAP_SECONDS)
    parts = []
    for record in records:
        audio = cache / record["audio"]
        if sha256(audio) != record["audio_sha256"]:
            raise SystemExit(f"{audio}: hash differs from the manifest")
        parts.append(read_pcm(audio))
    pcm = gap.join(parts)
    # stt prints its VAD line only for inputs of 30 s or more; check_vad needs that line.
    pcm += b"\0\0" * max(0, int(RATE * MIN_SECONDS) - len(pcm) // 2)
    write_wav(dest, pcm)
    return len(pcm) / 2 / RATE


def run(command: list[str], log: Path, timeout: int) -> float:
    started = time.monotonic()
    with log.open("wb") as handle:
        result = subprocess.run(command, stdout=handle, stderr=subprocess.STDOUT, timeout=timeout)
    if result.returncode != 0:
        lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
        # Download progress is one line per 8 KiB; leave it out so the error is visible.
        print("\n".join([l for l in lines if not l.startswith("[download]")][-60:]))
        raise SystemExit(f"{command[0]} exited with {result.returncode}; log: {log}")
    return time.monotonic() - started


def check_segments(name: str, segments: list[dict], seconds: float) -> list[str]:
    problems = []
    previous_start = -1
    for seg in segments:
        if seg["end_ms"] < seg["start_ms"]:
            problems.append(f"{name}: segment {seg['idx']} ends before it starts")
        if seg["start_ms"] < previous_start:
            problems.append(f"{name}: segment {seg['idx']} starts before the one before it")
        if seg["end_ms"] > seconds * 1000 + 500:
            problems.append(f"{name}: segment {seg['idx']} ends after the audio")
        previous_start = seg["start_ms"]
    return problems


def check_vad(name: str, log: Path, expect_speech: bool) -> list[str]:
    """The pipeline falls back to raw audio when VAD fails, so prove from the log that it ran."""
    lines = [l for l in log.read_text(encoding="utf-8", errors="replace").splitlines()
             if l.startswith("stt vad: ")]
    wanted = " spans, kept " if expect_speech else "no speech found"
    if not any(wanted in line for line in lines):
        return [f"{name}: the log has no 'stt vad: ...{wanted}...' line, so VAD did not run"]
    return []


def check_terms(name: str, log: Path, terms: list[str]) -> list[str]:
    """A run whose terms never reach Whisper looks like a run without terms, so read the log."""
    wanted = f"stt terms: using {len(terms)} of {len(terms)} terms, "
    lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
    if terms and not any(line.startswith(wanted) for line in lines):
        return [f"{name}: the log has no '{wanted}...' line, so Whisper did not get the terms"]
    return []


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--manifest", type=Path, required=True, help="eval/stt/download.py output")
    parser.add_argument("--models", type=Path, required=True)
    parser.add_argument("--cli", type=Path, required=True, help="transcribe_diarize_cli binary")
    parser.add_argument("--llm", type=Path, required=True, help="mojiroku-llm binary")
    parser.add_argument("--whisper-file", default="ggml-base.bin")
    parser.add_argument("--llm-model", default="qwen2.5-0.5b-instruct-q4_k_m.gguf")
    parser.add_argument("--max-cer-ja", type=float, required=True)
    parser.add_argument("--max-wer-en", type=float, required=True)
    parser.add_argument("--work", type=Path, required=True, help="new directory for outputs")
    parser.add_argument("--timeout", type=int, default=900, help="seconds per process")
    args = parser.parse_args()
    args.cli, args.llm = args.cli.resolve(), args.llm.resolve()

    args.work.mkdir(parents=True)
    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    cache = args.manifest.parent
    limits = {"ja": args.max_cer_ja, "en": args.max_wer_en}
    problems: list[str] = []
    rows = []
    total = 0.0

    # The Japanese clip runs again with terms (ADR-0059), under the same error limit.
    for name, language, terms in (("ja", "ja", []), ("en", "en", []), ("ja+terms", "ja", TERMS)):
        records = [r for r in manifest["records"] if r["language"] == language]
        if not records:
            raise SystemExit(f"no {language} records in {args.manifest}")
        audio = args.work / f"{language}.wav"
        seconds = join_clips(records, cache, audio)
        if not terms:
            total += seconds
        out = args.work / f"{name}.json"
        prompt = args.work / f"{name}-prompt.txt"
        elapsed = run([str(args.cli), str(audio), str(args.models), language, str(out),
                       "--whisper-file", args.whisper_file, "--summary-prompt", str(prompt),
                       *(["--terms", ",".join(terms)] if terms else [])],
                      args.work / f"{name}.log", args.timeout)
        segments = json.loads(out.read_text(encoding="utf-8"))
        problems += check_segments(name, segments, seconds)
        problems += check_vad(name, args.work / f"{name}.log", expect_speech=True)
        problems += check_terms(name, args.work / f"{name}.log", terms)
        if not any(seg.get("speaker_id") for seg in segments):
            problems.append(f"{name}: no segment has a speaker")
        joiner = "" if language == "ja" else " "
        result = score(joiner.join(r["reference"] for r in records),
                       joiner.join(seg["text"].strip() for seg in segments), language)
        metric = "CER" if language == "ja" else "WER"
        if result["rate"] > limits[language]:
            problems.append(f"{name}: {metric} {result['rate']:.3f} is over {limits[language]}")
        speakers = len({seg["speaker_id"] for seg in segments if seg.get("speaker_id")})
        rows.append((name, f"{len(records)} clips, {seconds:.0f} s", f"{metric} {result['rate']:.3f}"
                     f" (limit {limits[language]})", f"{len(segments)} segments, {speakers} speakers",
                     f"{elapsed:.0f} s"))

    if total > MAX_TOTAL_SECONDS:
        problems.append(f"clips are {total:.0f} s; keep them under {MAX_TOTAL_SECONDS:.0f} s")

    silence = args.work / "silence.wav"
    write_wav(silence, b"\0\0" * int(RATE * SILENCE_SECONDS))
    for name, terms in (("silence", []), ("silence+terms", TERMS)):
        out = args.work / f"{name}.json"
        elapsed = run([str(args.cli), str(silence), str(args.models), "ja", str(out),
                       "--whisper-file", args.whisper_file, "--allow-empty",
                       *(["--terms", ",".join(terms)] if terms else [])],
                      args.work / f"{name}.log", args.timeout)
        segments = json.loads(out.read_text(encoding="utf-8"))
        problems += check_vad(name, args.work / f"{name}.log", expect_speech=False)
        if segments:
            problems.append(f"{name}: {len(segments)} segments of text from digital silence (ADR-0031)")
        rows.append((name, f"{SILENCE_SECONDS:.0f} s", "-", f"{len(segments)} segments", f"{elapsed:.0f} s"))

    # Quality is not checked: a 0.5B model only shows that the sidecar loads, prompts and stops.
    summary = args.work / "summary.txt"
    started = time.monotonic()
    with summary.open("wb") as handle, (args.work / "summary.log").open("wb") as log:
        result = subprocess.run([str(args.llm), str(args.models / args.llm_model),
                                 str(args.work / "en-prompt.txt"), "64", "--lang", "en"],
                                stdout=handle, stderr=log, timeout=args.timeout)
    elapsed = time.monotonic() - started
    text = summary.read_text(encoding="utf-8", errors="replace").strip()
    if result.returncode != 0:
        problems.append(f"summary: mojiroku-llm exited with {result.returncode}")
    elif not text:
        problems.append("summary: mojiroku-llm printed nothing")
    rows.append(("summary", "en transcript", "-", f"{len(text)} characters", f"{elapsed:.0f} s"))

    # Issue #363: one run answers every line in order. Quality and error count are not checked.
    lines = ["Good morning.", 'We review the "budget"\nand the schedule.', "", "本日の議題を確認します。"]
    lines_file = args.work / "lines.json"
    lines_file.write_text(json.dumps([{"text": text, "before": [t for t in lines[:i] if t]}
                                      for i, text in enumerate(lines)], ensure_ascii=False), encoding="utf-8")
    started = time.monotonic()
    with (args.work / "lines.log").open("wb") as log:
        result = subprocess.run([str(args.llm), "--translate-lines", str(args.models / args.llm_model),
                                 str(lines_file), "ja"], stdout=subprocess.PIPE, stderr=log,
                                timeout=args.timeout)
    elapsed = time.monotonic() - started
    answers = [json.loads(line) for line in result.stdout.decode("utf-8").splitlines()]
    if result.returncode != 0:
        problems.append(f"translate-lines: mojiroku-llm exited with {result.returncode}")
    if [a.get("index") for a in answers] != list(range(len(lines))):
        problems.append(f"translate-lines: {len(answers)} answers are not one per line in order")
    elif not all(("text" in a) != ("error" in a) for a in answers):
        problems.append("translate-lines: an answer has neither or both of text and error")
    errors = sum("error" in a for a in answers)
    rows.append(("translate-lines", f"{len(lines)} lines", "-", f"{len(answers)} answers, {errors} errors",
                 f"{elapsed:.0f} s"))

    # ADR-0080: one process answers several turns, each with its captions side by side.
    turns = [[text for text in lines if text] * 3, [lines[0]]]
    started = time.monotonic()
    with (args.work / "live.log").open("wb") as log:
        result = subprocess.run([str(args.llm), "--translate-live", str(args.models / args.llm_model), "ja"],
                                input="".join(json.dumps(turn) + "\n" for turn in turns).encode(),
                                stdout=subprocess.PIPE, stderr=log, timeout=args.timeout)
    elapsed = time.monotonic() - started
    answers = [json.loads(line) for line in result.stdout.decode("utf-8").splitlines()]
    if result.returncode != 0:
        problems.append(f"translate-live: mojiroku-llm exited with {result.returncode}")
    ends = [i for i, answer in enumerate(answers) if answer.get("done")]
    found = [sorted(a["index"] for a in answers[start:end]) for start, end in zip([0, *(i + 1 for i in ends)], ends)]
    if found != [list(range(len(turn))) for turn in turns]:
        problems.append("translate-live: the answers of a turn are not one per caption")
    elif not all(("text" in a) != ("error" in a) for a in answers if not a.get("done")):
        problems.append("translate-live: an answer has neither or both of text and error")
    errors = sum("error" in a for a in answers)
    rows.append(("translate-live", f"{len(turns)} turns", "-",
                 f"{len(answers) - len(ends)} answers, {errors} errors", f"{elapsed:.0f} s"))

    table = ["| Input | Audio | Error rate | Output | Time |", "|---|---|---|---|---|"]
    table += ["| " + " | ".join(row) + " |" for row in rows]
    report = "\n".join(["### Pipeline E2E", "", *table, ""])
    print(report)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as handle:
            handle.write(report + "\n")
    for problem in problems:
        print(f"::error::{problem}")
    if problems:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
