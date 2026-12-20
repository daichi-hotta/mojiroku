"""Check both shipping model tiers against the pipeline's Japanese minutes prompt."""

import os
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


def check(work: Path, models: Path, sidecar: Path) -> None:
    files = sorted(models.glob("*.gguf"))
    if len(files) != 2:
        raise SystemExit(f"expected both production models, found {files}")
    prompt = work / "ja-prompt.txt"
    for model in files:
        start = time.monotonic()
        result = subprocess.run(
            [sidecar, model, prompt, "--lang", "ja", "--no-think"],
            capture_output=True, check=False, timeout=900,
        )
        elapsed = time.monotonic() - start
        (work / f"{model.stem}.log").write_bytes(result.stderr)
        result.check_returncode()
        text = result.stdout.decode().strip()
        (work / f"{model.stem}.txt").write_text(text, encoding="utf-8")
        report = f"{model.name}: {len(text)} characters in {elapsed:.1f} s"
        print(report, flush=True)
        if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(summary, "a", encoding="utf-8") as handle:
                print(f"- {report}", file=handle)
        if not text or any(marker in text for marker in ("<think>", "</think>", "<|im_")):
            raise SystemExit(f"{model.name}: empty summary or leaked model control text")
        check_japanese(text)
        if b"generation limit reached" in result.stderr:
            raise SystemExit(f"{model.name}: truncated minutes")


if __name__ == "__main__":
    check(*(Path(arg) for arg in sys.argv[1:]))
