"""Check both shipping model tiers against the pipeline's Japanese minutes prompt: Japanese prose,
no control text, not truncated, and the 決まったこと / やること / 話の流れ structure (Issue #222)."""

import os
import re
from pathlib import Path
import subprocess
import sys
import time
import unicodedata


def check_japanese(text: str) -> None:
    # A list marker or a loanword alone does not establish Japanese prose.
    hiragana = sum("ぁ" <= char <= "ゖ" for char in text)
    if hiragana < max(3, len(text) * 0.03):
        raise SystemExit("too little Japanese prose in the minutes")
    # Independently check the Windows-31J rule and exceptions from ADR-0043.
    for char in set(text):
        if not unicodedata.name(char, "").startswith(("CJK UNIFIED", "CJK COMPATIBILITY IDEOGRAPH")):
            continue
        if char in "个价" or not char.encode("cp932", errors="ignore"):
            raise SystemExit(f"unexpected ideograph in Japanese minutes: {char}")


HEADINGS = {
    "ja": ("決まったこと", "やること", "話の流れ"),
    "en": ("decisions", "to-dos", "flow"),
}
NOTHING = {"なし", "none", "- なし", "- none"}
FLOW_ITEM = re.compile(r"^\s*(?:[-*・]|\d+\.)\s*\d{2,3}:\d{2}\s")


def heading(line: str) -> str | None:
    line = line.strip()
    if not line.startswith(("#", "**")):
        return None
    return line.lstrip("#").strip().strip("*").strip().rstrip(":：").lower()


def check_structure(text: str, language: str) -> None:
    """The minutes keep the three sections in order, and the flow items start with mm:ss (Issue #222)."""
    want = HEADINGS[language]
    lines = [line.strip() for line in text.splitlines()]
    heads = [h for h in map(heading, lines) if h is not None]
    if [h for h in heads if h in want] != list(want):
        raise SystemExit(f"minutes headings {heads} are not {list(want)} in this order")
    flow = lines[next(i for i, line in enumerate(lines) if heading(line) == want[2]) + 1 :]
    items = [line for line in flow if line and heading(line) is None and line.lower() not in NOTHING]
    if not items or not all(FLOW_ITEM.match(line) for line in items):
        raise SystemExit(f"flow items do not start with mm:ss: {items}")


def check(work: Path, models: Path, sidecar: Path) -> None:
    files = sorted(models.glob("*.gguf"))
    if len(files) != 2:
        raise SystemExit(f"expected both production models, found {files}")
    for language in ("ja", "en"):
        prompt = work / f"{language}-prompt.txt"
        for model in files:
            name = f"{model.stem}-{language}"
            start = time.monotonic()
            result = subprocess.run(
                [sidecar, model, prompt, "--lang", language, "--no-think"],
                capture_output=True, check=False, timeout=900,
            )
            elapsed = time.monotonic() - start
            (work / f"{name}.log").write_bytes(result.stderr)
            result.check_returncode()
            text = result.stdout.decode().strip()
            (work / f"{name}.txt").write_text(text, encoding="utf-8")
            report = f"{model.name} ({language}): {len(text)} characters in {elapsed:.1f} s"
            print(report, flush=True)
            if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
                with open(summary, "a", encoding="utf-8") as handle:
                    print(f"- {report}", file=handle)
            if not text or any(marker in text for marker in ("<think>", "</think>", "<|im_")):
                raise SystemExit(f"{name}: empty summary or leaked model control text")
            if language == "ja":
                check_japanese(text)
            check_structure(text, language)
            if b"generation limit reached" in result.stderr:
                raise SystemExit(f"{name}: truncated minutes")


def measure(work: Path, models: Path, sidecar: Path) -> None:
    """Count what is wrong in the models' minutes, answers and translations of invented meetings
    (Issue #190). The counts go to the job summary. Neither a bad count nor an error fails the job."""
    cli = "target/release/examples/summary_eval_cli"
    build = ["cargo", "build", "--release", "--locked", "-p", "mojiroku-core", "--example", "summary_eval_cli"]
    try:
        subprocess.run(build, check=True)
        # `timeout` sends SIGTERM, so that run.py still writes the counts it has.
        subprocess.run(["timeout", "35m", sys.executable, "eval/summary/run.py",
                        models, sidecar, cli, work, "--quick"], check=True)
    except (OSError, subprocess.SubprocessError) as error:
        print(f"::warning::the check on invented meetings did not finish: {error}", flush=True)


if __name__ == "__main__":
    paths = [Path(arg) for arg in sys.argv[1:]]
    check(*paths)
    measure(*paths)
