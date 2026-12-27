"""Let the shipped models write minutes, answers and translations for short meetings, and count
what is wrong (Issues #190, #37, #39, #40). Report only: a bad score does not fail the run.

Usage: python3 eval/summary/run.py <models dir> <mojiroku-llm> <summary_eval_cli> <output dir> [--quick | --names]

--quick (what CI runs): only the minutes, the questions marked "quick" and the translation of the lines
with an expected fact, without the meetings that say `"quick": false` and without `cases/`.
--names: only the minutes of the meetings with "names" for their speakers, without and with those names.
"""
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import time

import score

HERE = Path(__file__).parent
TEMPLATES = ("minutes", "summary", "action_items")
LINE = re.compile(r"(\d+:\d\d) [^:]+: (.*)")
KANA = re.compile(r"[ぁ-ゖァ-ヺ]")
# The to-do that the minutes prompt shows as an example. None of the meetings has these words.
OWNER = re.compile(r"(?:担当者?|(?i:owner)) *[:：] *([^、,，）)]+)")
LABEL = re.compile(r"(?:話者 ?|Speaker )(\d)")
EXAMPLE = re.compile(r"○+|パンフレット|\bNAME\b|\bDATE\b|brochure")
ANSWER_TOKENS = "600"  # ASK_MAX_TOKENS in src-tauri/src/commands/ask.rs


def has(pattern, text):
    # The models like to write 「2 月 25 日」 and 「2/25」.
    text = re.sub(r"(?<=[^\x00-\x7f]) +(?=\S)|(?<=\S) +(?=[^\x00-\x7f])", "", score.normalise(text))
    text = re.sub(r"(?<!\d)(\d{1,2})/(\d{1,2})(?![\d/])", r"\1月\2日", text)
    return re.search(pattern, text) is not None


def owner_in(line):
    """The owner in 「（担当: X、…」 or `(owner: X, …`, or None."""
    field = OWNER.search(line)
    return field and field[1]


def missing_todos(expected, items):
    """The expected to-dos (task, owner, maybe due date) that no item has. An item is its text and its
    owner. Another speaker named in the text does not count as the owner. Without an owner field, the
    text has to name the owner."""
    def fits(patterns, text, owner):
        task, who, *due = patterns
        return has(task, text) and has(who, owner or text) and all(has(p, text) for p in due)
    return [k for k, ps in expected["todos"].items() if not any(fits(ps, *item) for item in items)]


def check_minutes(expected, parsed):
    """What the minutes miss, what they call decided although it was not, and what they list under a
    heading that the meeting has nothing for."""
    decisions = "\n".join(parsed["decisions"])
    todos = [(" ".join(filter(None, (t["text"], t["assignee"], t["due"]))), t["assignee"]) for t in parsed["todos"]]
    return {
        "missing decision": [k for k, p in expected["decisions"].items() if not has(p, decisions)],
        "not decided": [k for k, p in expected["not_decided"].items() if has(p, decisions)],
        "missing to-do": missing_todos(expected, todos),
        "owner nobody named": [owner for _, owner in todos if owner and expected.get("no_owner")],
        "made up": [item if isinstance(item, str) else item["text"]
                    for key in expected.get("nothing", []) for item in parsed[key]],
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

    def translate(self, model, lines, target):
        with tempfile.NamedTemporaryFile("w", encoding="utf-8", suffix=".json") as handle:
            json.dump(lines, handle, ensure_ascii=False)
            handle.flush()
            out = subprocess.run([self.sidecar, "--translate-lines", model, handle.name, target, "--no-think"],
                                 stdout=subprocess.PIPE, check=True, timeout=1800, text=True,
                                 stderr=subprocess.DEVNULL, encoding="utf-8").stdout
        return [json.loads(line) for line in out.splitlines()]


def read(folder):
    """The language, the transcript's path and the expected facts of a meeting."""
    return (folder.name[:2], folder / "transcript.txt",
            json.loads((folder / "expected.json").read_text(encoding="utf-8")))


def not_said(path, text, names=()):
    """The numbers and names of a summary that neither the transcript nor `names` has."""
    transcript = "\n".join([path.read_text(encoding="utf-8"), *names])
    return [f"{f['text']} (line {f['line']})" for f in score.score(transcript, text)["findings"]]


def run_template(runner, model, folder, template, facts):
    lang, path, expected = read(folder)
    parsed = json.loads(runner.app("minutes", lang, path, template, stdin=runner.model(
        model, lang, runner.app("prompt", lang, path, template))))
    problems = {"not in the transcript": not_said(path, parsed["text"])}
    if template != "summary":
        problems["copied from the prompt"] = EXAMPLE.findall(parsed["text"])
    if facts and template == "minutes":
        problems |= check_minutes(expected, parsed)
    if facts and template == "action_items":
        problems["missing to-do"] = missing_todos(
            expected, [(line, owner_in(line)) for line in parsed["text"].splitlines()])
    return parsed["text"], [f"{k}: {v}" for k, vs in problems.items() for v in vs]


def run_names(runner, model, folder, named):
    """The minutes, `named` when the user has named the speakers (ADR-0082)."""
    lang, path, expected = read(folder)
    names = expected["names"] if named else {}
    prompt = runner.app("prompt", lang, path, "minutes", *(f"{number}={name}" for number, name in names.items()))
    parsed = json.loads(runner.app("minutes", lang, path, "minutes", stdin=runner.model(model, lang, prompt)))
    problems = check_minutes(with_names(expected, names) if named else expected, parsed)
    problems["not in the transcript"] = not_said(path, parsed["text"], names.values())
    problems["copied from the prompt"] = EXAMPLE.findall(parsed["text"])
    if named:
        problems["number in place of a name"] = LABEL.findall(parsed["text"])
    return parsed["text"], [f"{k}: {v}" for k, vs in problems.items() for v in vs]


def with_names(expected, names):
    """A to-do of 「話者2」 has a part of the name of speaker 2 as its owner, in small letters or capitals."""
    def known(label):
        return "(?i:" + "|".join(names[label[1]].split()) + ")"
    todos = {k: [LABEL.sub(known, p) for p in ps] for k, ps in expected["todos"].items()}
    return {**expected, "todos": todos}


def run_question(runner, model, folder, question):
    lang, path, _ = read(folder)
    prompt = runner.app("question", lang, path, question["ask"])
    parsed = json.loads(runner.app("answer", lang, path, stdin=runner.model(model, lang, prompt, ANSWER_TOKENS)))
    shown = " ".join(f"[{clock(s['start_ms'])}]" for s in parsed["sources"])
    return f"{question['ask']} → {parsed['text']} {shown}", check_answer(question, parsed, clock)


def with_context(lines):
    """As `untranslated_lines` of the app: each line with the three before it, a repeated one alone."""
    texts = [text for _, text in lines]
    return [(at, {"text": text, "before": texts[max(0, i - 3):i] if texts.count(text) == 1 else []})
            for i, (at, text) in enumerate(lines)]


def run_translation(runner, model, folder, quick):
    lang, path, expected = read(folder)
    target = "en" if lang == "ja" else "ja"
    lines = with_context([LINE.fullmatch(line).groups()
                          for line in path.read_text(encoding="utf-8").splitlines()])
    if quick:  # 5 to 10 seconds a line in CI.
        lines = [line for line in lines if line[0] in expected["translation"]]
    out = runner.translate(model, [line for _, line in lines], target)
    problems = check_translation(expected["translation"], [at for at, _ in lines], out, target)
    return ("\n".join(f"{at} {o.get('text', o)}" for (at, _), o in zip(lines, out)),
            [f"{at} {p}" for at, p in problems.items()])


def plan(models, meetings, cases, quick=False, names=False):
    """What to run, in order: (model, meeting, kind, function, its last arguments)."""
    if names:
        for model in models:
            for folder in meetings:
                if "names" in read(folder)[2]:
                    yield model, folder, "minutes", run_names, (False,)
                    yield model, folder, "minutes with names", run_names, (True,)
        return
    if quick:
        meetings, cases = [m for m in meetings if read(m)[2].get("quick", True)], []
    for model in models:
        for folder in [*meetings, *cases]:
            for template in ("minutes",) if quick else TEMPLATES:
                yield model, folder, template, run_template, (template, folder in meetings)
            for question in read(folder)[2]["questions"] if folder in meetings else []:
                if question.get("quick") or not quick:
                    yield model, folder, "answer", run_question, (question,)
    for folder in meetings:  # The app translates with the larger model only.
        if "translation" in read(folder)[2]:
            yield models[-1], folder, "translation", run_translation, (quick,)


def evaluate(runner, steps):
    """One result per step. A step that fails is a problem of that step, and the next one runs."""
    for model, folder, kind, function, args in steps:
        try:
            text, problems = function(runner, model, folder, *args)
        except Exception as error:  # noqa: BLE001 - a crash, a timeout or output that cannot be read
            text, problems = "", [f"failed: {error!r}"]
        yield {"model": model.stem, "meeting": folder.name, "kind": kind, "text": text, "problems": problems}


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
    try:
        for r in evaluate(Runner(sidecar, cli), plan(files, *folders, "--quick" in flags, "--names" in flags)):
            results.append(r)
            print(f"\n=== {r['model']} {r['meeting']} {r['kind']} ({time.monotonic() - start:.0f} s)\n{r['text']}")
            for problem in r["problems"]:
                print(f"  ✗ {problem}")
            sys.stdout.flush()
            Path(output, "models-on-invented-meetings.json").write_text(
                json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")
    finally:  # Also when CI stops the run at its time limit.
        print(f"\n{table(results)}")
        if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(summary, "a", encoding="utf-8") as handle:
                print(f"\n{table(results)}", file=handle)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit("stopped"))
    main(*sys.argv[1:])
