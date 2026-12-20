"""Download the small models the CI pipeline check uses. Python 3.10+, standard library only.

The app's own models (Silero VAD and the two speaker-separation models) are not listed here:
the pipeline downloads them itself through `mojiroku_core::models`, which pins their hashes.
This script only adds what the app never ships: a small Whisper model and a tiny GGUF model.
"""

import argparse
import hashlib
from pathlib import Path
import urllib.request

# Each URL is pinned to a commit, so an upstream change cannot swap the file under the hash.
MODELS = {
    # Whisper base (multilingual), MIT. Same repository and revision as the app's Whisper models.
    "ggml-base.bin": (
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/"
        "5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base.bin",
        "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
    ),
    # Qwen2.5 0.5B Instruct, Q4_K_M, Apache-2.0. Only checks that the summary path completes.
    "qwen2.5-0.5b-instruct-q4_k_m.gguf": (
        "https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/"
        "df5bf01389a39c743ab467d734bf501681e041c5/qwen2.5-0.5b-instruct-q4_k_m.gguf",
        "74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db",
    ),
}


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def fetch(name: str, url: str, expected: str, folder: Path) -> str | None:
    """Return an error message, or None when the file is in place with the pinned hash."""
    dest = folder / name
    if dest.exists() and sha256(dest) == expected:
        print(f"cached {name}", flush=True)
        return None
    partial = dest.with_suffix(dest.suffix + ".part")
    with urllib.request.urlopen(url, timeout=120) as response, partial.open("wb") as out:
        while chunk := response.read(1 << 20):
            out.write(chunk)
    actual = sha256(partial)
    if actual != expected:
        partial.unlink()
        return f"{name}: sha256 {actual} does not match the pinned {expected!r}"
    partial.replace(dest)
    print(f"downloaded {name}", flush=True)
    return None


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("models", type=Path, help="models directory passed to the pipeline")
    parser.add_argument("--summary-only", action="store_true")
    args = parser.parse_args()
    args.models.mkdir(parents=True, exist_ok=True)
    errors = [e for name, (url, expected) in MODELS.items()
              if not args.summary_only or name.endswith(".gguf")
              if (e := fetch(name, url, expected, args.models))]
    if errors:
        raise SystemExit("\n".join(errors))


if __name__ == "__main__":
    main()
