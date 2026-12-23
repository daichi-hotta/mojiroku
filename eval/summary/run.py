"""Let the shipped models write minutes, answers and translations for invented meetings, and count
what is wrong (Issues #190, #37, #39, #40). Report only: a bad score does not fail the run.

Usage: python3 eval/summary/run.py <models dir> <mojiroku-llm> <summary_eval_cli> <output dir> [--quick]

--quick (what CI runs): only the minutes, the questions marked "quick" and the translation, without
the meetings that say `"quick": false` and without `cases/`.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

import score

HERE = Path(__file__).parent
TEMPLATES = ("minutes", "summary", "action_items")
KANA = re.compile(r"[ぁ-ゖァ-ヺ]")
ANSWER_TOKENS = "600"  # ASK_MAX_TOKENS in src-tauri/src/commands/ask.rs


def has(pattern, text):
    # The models like to write 「2 月 25 日」 and 「2/25」.
    text = re.sub(r"(?<=[^\x00-\x7f]) +(?=\S)|(?<=\S) +(?=[^\x00-\x7f])", "", score.normalise(text))
    text = re.sub(r"(?<!\d)(\d{1,2})/(\d{1,2})(?![\d/])", r"\1月\2日", text)
    return re.search(pattern, text) is not None


def check_minutes(expected, parsed):
    """What the minutes miss, and what they call decided although it was not."""
    decisions = "\n".join(parsed["decisions"])
    todos = [" ".join(filter(None, (t["text"], t["assignee"], t["due"]))) for t in parsed["todos"]]
    return {
        "missing decision": [k for k, p in expected["decisions"].items() if not has(p, decisions)],
        "not decided": [k for k, p in expected["not_decided"].items() if has(p, decisions)],
        "missing to-do": [k for k, ps in expected["todos"].items()
                          if not any(all(has(p, t) for p in ps) for t in todos)],
    }


def check_answer(question, parsed, clock):
    """The problems of one answer. `clock` turns a source's milliseconds into mm:ss."""
    if question.get("found") is False:  # In its own words, without a source, is fine too.
        return ["answered although the meeting does not say"] if parsed["sources"] else []
    if not parsed["found"]:
        return ["says that the meeting does not say"]
    problems = [f"lacks {p}" for p in question["answer"] if not has(p, parsed["text"])]
    if not {clock(s["start_ms"]) for s in parsed["sources"]} & set(question["source"]):
        problems.append("does not show the right line")
    return problems


def check_translation(expected, times, lines, target):
    """Problems per line time: an error, the wrong language, or a missing fact."""
    problems = {}
    for at, line in zip(times, lines, strict=True):
        text = line.get("text", "")
        if not text:
            problems[at] = "no translation"
        elif target == "en" and KANA.search(text) or target == "ja" and not KANA.search(text):
            problems[at] = f"not in {target}: {text}"
        elif at in expected and not has(expected[at], text):
            problems[at] = f"lacks {expected[at]}: {text}"
    return problems


def clock(ms):
    return f"{ms // 60000:02}:{ms // 1000 % 60:02}"


class Runner:
    def __init__(self, sidecar, cli):
        self.sidecar, self.cli = sidecar, cli

    def app(self, *args, stdin=None):
        """The app's own prompt building and parsing."""
        return subprocess.run([self.cli, *args], input=stdin, capture_output=True, check=True,
                              text=True, encoding="utf-8").stdout

    def model(self, model, lang, prompt, *limit):
        with tempfile.NamedTemporaryFile("w", encoding="utf-8", suffix=".txt") as handle:
            handle.write(prompt)
            handle.flush()
            return subprocess.run([self.sidecar, model, handle.name, *limit, "--lang", lang, "--no-think"],
                                  stdout=subprocess.PIPE, check=True, timeout=900, text=True,
                                  stderr=subprocess.DEVNULL, encoding="utf-8").stdout

    def translate(self, model, texts, target):
        with tempfile.NamedTemporaryFile("w", encoding="utf-8", suffix=".json") as handle:
            json.dump(texts, handle, ensure_ascii=False)
            handle.flush()
            out = subprocess.run([self.sidecar, "--translate-lines", model, handle.name, target, "--no-think"],
                                 stdout=subprocess.PIPE, check=True, timeout=1800, text=True,
                                 stderr=subprocess.DEVNULL, encoding="utf-8").stdout
        return [json.loads(line) for line in out.splitlines()]


def evaluate(runner, models, meetings, cases, quick=False):
    """One result per model output, in the order of the runs."""
    templates, cases = (("minutes",), []) if quick else (TEMPLATES, cases)
    for model in models:
        for folder in [*meetings, *cases]:
            lang, path = folder.name[:2], folder / "transcript.txt"
            transcript = path.read_text(encoding="utf-8")
            expected = json.loads((folder / "expected.json").read_text(encoding="utf-8"))
            if quick and expected.get("quick") is False:
                continue
            base = {"model": model.stem, "meeting": folder.name}
            for template in templates:
                raw = runner.model(model, lang, runner.app("prompt", lang, path, template))
                parsed = json.loads(runner.app("minutes", lang, stdin=raw))
                problems = {"not in the transcript": [f"{f['text']} (line {f['line']})" for f in
                                                      score.score(transcript, parsed["text"])["findings"]]}
                if template == "minutes" and folder in meetings:
                    problems |= check_minutes(expected, parsed)
                yield base | {"kind": template, "text": parsed["text"],
                              "problems": [f"{k}: {v}" for k, vs in problems.items() for v in vs]}
            for question in expected["questions"] if folder in meetings else []:
                if quick and not question.get("quick"):
                    continue
                raw = runner.model(model, lang, runner.app("question", lang, path, question["ask"]),
                                   ANSWER_TOKENS)
                parsed = json.loads(runner.app("answer", lang, path, stdin=raw))
                shown = " ".join(f"[{clock(s['start_ms'])}]" for s in parsed["sources"])
                yield base | {"kind": "answer", "text": f"{question['ask']} → {parsed['text']} {shown}",
                              "problems": check_answer(question, parsed, clock)}
    for folder in meetings:  # The app translates with the larger model only.
        expected = json.loads((folder / "expected.json").read_text(encoding="utf-8")).get("translation")
        if not expected:
            continue
        target = "en" if folder.name.startswith("ja") else "ja"
        lines = [re.fullmatch(r"(\d+:\d\d) [^:]+: (.*)", line).groups() for line in
                 (folder / "transcript.txt").read_text(encoding="utf-8").splitlines()]
        out = runner.translate(models[-1], [text for _, text in lines], target)
        problems = check_translation(expected, [at for at, _ in lines], out, target)
        yield {"model": models[-1].stem, "meeting": folder.name, "kind": "translation",
               "text": "\n".join(f"{at} {o.get('text', o)}" for (at, _), o in zip(lines, out)),
               "problems": [f"{at} {p}" for at, p in problems.items()]}


def table(results):
    """Markdown: per model and kind, how many outputs have no problem and how many problems there are."""
    rows = {}
    for r in results:
        row = rows.setdefault((r["model"], r["kind"]), [0, 0, 0])
        row[0] += 1
        row[1] += not r["problems"]
        row[2] += len(r["problems"])
    return "\n".join(["| Model | Output | Runs | Without a problem | Problems |", "|---|---|---|---|---|",
                      *(f"| {m} | {k} | {n} | {ok} | {bad} |" for (m, k), (n, ok, bad) in rows.items())])


def main(models, sidecar, cli, output, *flags):
    # Smaller model first; the larger one also translates.
    files = sorted(Path(models).glob("*.gguf"), key=lambda p: p.stat().st_size)
    folders = [sorted(p for p in (HERE / name).iterdir() if p.is_dir()) for name in ("meetings", "cases")]
    results, start = [], time.monotonic()
    for r in evaluate(Runner(sidecar, cli), files, *folders, quick="--quick" in flags):
        results.append(r)
        print(f"\n=== {r['model']} {r['meeting']} {r['kind']} ({time.monotonic() - start:.0f} s)\n{r['text']}")
        for problem in r["problems"]:
            print(f"  ✗ {problem}")
        sys.stdout.flush()
    Path(output, "models-on-invented-meetings.json").write_text(
        json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"\n{table(results)}")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as handle:
            print(f"\n{table(results)}", file=handle)


if __name__ == "__main__":
    main(*sys.argv[1:])
