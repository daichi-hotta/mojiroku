"""Drive the built app like a person: record public speech from a virtual microphone, wait for the
transcript and a summary, and check them in the app's SQLite database (Issue #175).

The runner must already route audio through a loopback device (BlackHole) so that what `afplay`
plays comes back as the default microphone input. See eval/app/README.md.
"""

import argparse
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "stt"))
from check import join_clips  # noqa: E402
from metrics import score  # noqa: E402

DATA_DIR = Path.home() / "Library/Application Support/com.daichi0812.mojiroku"
# Japanese UI labels the driver presses or waits for (frontend/src/i18n/ja.ts).
RECORD_MIC = "マイクで録音"
STOP_AND_TRANSCRIBE = "停止して文字起こし"
CREATE_MINUTES = "議事録を作成"
# Words of the summary modal's progress lines (`templateModal.progress*` in ja.ts), printed while waiting.
PROGRESS_WORDS = ("DL中", "生成中", "待っています")


def alerts(lines: list[str]) -> list[str]:
    """Text inside role="alert" elements; the app uses that role only for errors."""
    found, depth = [], None
    for line in lines:
        indent = len(line) - len(line.lstrip())
        if depth is not None and indent <= depth:
            depth = None
        if depth is None and "[AXApplicationAlert]" in line:
            depth = indent
            continue
        if depth is not None and " " in line.strip():
            found.append(line.strip().split(" ", 1)[1])
    return found


class Run:
    def __init__(self, args: argparse.Namespace):
        self.args = args
        self.work: Path = args.work
        self.shots = 0
        self.app: subprocess.Popen | None = None
        self.rows: list[tuple[str, str, str]] = []
        self.started = time.monotonic()

    def step(self, name: str, result: str) -> None:
        elapsed = f"{time.monotonic() - self.started:.0f} s"
        self.rows.append((name, result, elapsed))
        print(f"[{elapsed}] {name}: {result}", flush=True)

    def screenshot(self, name: str) -> None:
        self.shots += 1
        try:
            subprocess.run(["screencapture", "-x", str(self.work / f"{self.shots:02d}-{name}.png")],
                           check=False, timeout=30)
        except subprocess.TimeoutExpired:
            print(f"screencapture timed out ({name})", flush=True)

    def ax(self, action: str, text: str, seconds: float) -> bool:
        assert self.app is not None
        try:
            # axdrive stops itself after `seconds`; the extra minute covers a hung accessibility call.
            result = subprocess.run([str(self.args.axdrive), action, str(self.app.pid), text, str(seconds)],
                                    capture_output=True, text=True, timeout=seconds + 60)
        except subprocess.TimeoutExpired:
            print(f"axdrive {action} \"{text}\" hung", flush=True)
            return False
        print(result.stdout.strip() or result.stderr.strip(), flush=True)
        return result.returncode == 0

    def screen_lines(self) -> list[str]:
        """The accessibility tree now, one indented line per element (also saved for the artifact)."""
        if self.app is None or self.app.poll() is not None:
            return []
        try:
            dump = subprocess.run([str(self.args.axdrive), "dump", str(self.app.pid)],
                                  capture_output=True, text=True, timeout=60)
        except subprocess.TimeoutExpired:
            print("axdrive dump hung", flush=True)
            return []
        (self.work / "ax-tree.txt").write_text(dump.stdout, encoding="utf-8")
        return dump.stdout.splitlines()

    def screen_text(self) -> list[str]:
        """The labels on screen now."""
        return [line.strip() for line in self.screen_lines() if " " in line.strip()]


    def fail(self, message: str) -> None:
        self.screenshot("failure")
        # The artifact has the full files; the job log gets enough to see what went wrong.
        print("--- labels on screen", *self.screen_text()[:150], sep="\n")
        log = self.work / "app.log"
        if log.exists():
            print("--- end of the app's log",
                  *log.read_text(encoding="utf-8", errors="replace").splitlines()[-80:], sep="\n")
        self.report()
        print(f"::error::{message}")
        raise SystemExit(1)

    def report(self) -> None:
        table = ["| Step | Result | Time |", "|---|---|---|"]
        table += ["| " + " | ".join(row) + " |" for row in self.rows]
        text = "\n".join(["### App E2E (real app, virtual microphone)", "", *table, ""])
        print(text)
        if os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as handle:
                handle.write(text + "\n")

    def db(self) -> sqlite3.Connection:
        return sqlite3.connect(f"file:{DATA_DIR / 'mojiroku.db'}?mode=ro", uri=True, timeout=5)

    def recording_ids(self) -> set[str]:
        try:
            with self.db() as db:
                return {row[0] for row in db.execute("SELECT id FROM recordings")}
        except sqlite3.OperationalError:
            return set()  # no database or no table yet

    def wait_for_transcript(self, earlier: set[str]) -> tuple[str, list[tuple]]:
        """Wait for the recording this run made; `earlier` holds the ids that existed before it."""
        deadline = time.monotonic() + self.args.transcribe_timeout
        while time.monotonic() < deadline:
            if self.app.poll() is not None:
                self.fail(f"the app exited with {self.app.returncode} while transcribing")
            try:
                with self.db() as db:
                    new = [r for r in db.execute("SELECT id FROM recordings ORDER BY created_at DESC")
                           if r[0] not in earlier]
                    row = new[0] if new else None
                    if row:
                        job = db.execute("SELECT status, error FROM jobs WHERE recording_id = ? AND kind != 'title'"
                                         " ORDER BY created_at DESC LIMIT 1", row).fetchone()
                        if job and job[0] == "failed":
                            self.fail(f"the transcription job failed: {job[1]}")
                        if job and job[0] == "done":
                            segments = db.execute("SELECT idx, start_ms, end_ms, text FROM segments"
                                                  " WHERE recording_id = ? ORDER BY idx", row).fetchall()
                            return row[0], segments
            except sqlite3.OperationalError:
                pass  # the app has not created the database or its tables yet
            time.sleep(3)
        self.fail(f"no finished transcript within {self.args.transcribe_timeout} s")
        raise AssertionError

    def wait_for_summary(self, recording_id: str) -> str:
        deadline = time.monotonic() + self.args.summary_timeout
        next_look = time.monotonic() + 30
        next_progress = time.monotonic() + 120
        while time.monotonic() < deadline:
            if self.app.poll() is not None:
                self.fail(f"the app exited with {self.app.returncode} while summarizing")
            with self.db() as db:
                row = db.execute("SELECT content FROM summaries WHERE recording_id = ? AND template_id = 'minutes'",
                                 (recording_id,)).fetchone()
            if row:
                return row[0]
            # summarize() writes nothing until it is done, and a failure shows only in the modal.
            if time.monotonic() >= next_look:
                next_look = time.monotonic() + 30
                lines = self.screen_lines()
                if errors := alerts(lines):
                    self.fail(f"the app showed an error while summarizing: {' / '.join(errors)}")
                if time.monotonic() >= next_progress:
                    next_progress = time.monotonic() + 120
                    shown = [l.strip() for l in lines if any(w in l for w in PROGRESS_WORDS)]
                    print(f"[{time.monotonic() - self.started:.0f} s] on screen: {shown[:6]}", flush=True)
            time.sleep(3)
        self.fail(f"no summary within {self.args.summary_timeout} s")
        raise AssertionError

    def main(self) -> None:
        args = self.args
        self.work.mkdir(parents=True)
        manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
        records = [r for r in manifest["records"] if r["language"] == "ja"]
        audio = self.work / "ja.wav"
        seconds = join_clips(records, args.manifest.parent, audio)
        self.step("Input", f"{len(records)} FLEURS ja clips, {seconds:.0f} s")

        # Japanese UI and a Japanese transcription hint, like a Japanese user's Settings.
        DATA_DIR.mkdir(parents=True, exist_ok=True)
        (DATA_DIR / "settings.json").write_text(
            json.dumps({"language": "ja", "transcribe_language": "ja"}), encoding="utf-8")

        log = (self.work / "app.log").open("wb")
        self.app = subprocess.Popen([str(args.app)], stdout=log, stderr=subprocess.STDOUT)
        if not self.ax("press", RECORD_MIC, 120):
            self.fail(f"the home screen never showed an enabled \"{RECORD_MIC}\" button")
        if not self.ax("wait", STOP_AND_TRANSCRIBE, 30):
            self.fail("recording did not start")
        self.step("Start microphone recording", "ok")
        self.screenshot("recording")

        # A local run may reuse a data folder with recordings and minutes from an earlier run.
        earlier = self.recording_ids()
        time.sleep(1)
        try:
            subprocess.run(["afplay", str(audio)], check=True, timeout=seconds + 60)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
            self.fail(f"playing the clips failed: {error}")
        time.sleep(1.5)
        if not self.ax("press", STOP_AND_TRANSCRIBE, 10):
            self.fail(f"could not press \"{STOP_AND_TRANSCRIBE}\"")
        self.step("Play the clips and stop", "ok")

        recording_id, segments = self.wait_for_transcript(earlier)
        hypothesis = "".join(seg[3].strip() for seg in segments)
        if not hypothesis:
            self.fail("the transcript is empty")
        result = score("".join(r["reference"] for r in records), hypothesis, "ja")
        self.step("Transcript", f"{len(segments)} segments, CER {result['rate']:.3f} (limit {args.max_cer_ja})")
        (self.work / "transcript.txt").write_text(hypothesis + "\n", encoding="utf-8")
        self.screenshot("transcript")
        if result["rate"] > args.max_cer_ja:
            self.fail(f"CER {result['rate']:.3f} is over {args.max_cer_ja}")

        if not self.ax("press", CREATE_MINUTES, 60):
            self.fail(f"could not press \"{CREATE_MINUTES}\" on the recording")
        summary = self.wait_for_summary(recording_id).strip()
        (self.work / "summary.md").write_text(summary + "\n", encoding="utf-8")
        if not summary:
            self.fail("the summary is empty")
        self.step("Minutes", f"{len(summary)} characters")
        self.screenshot("minutes")
        self.report()

    def close(self) -> None:
        if self.app is not None and self.app.poll() is None:
            self.app.terminate()
            try:
                self.app.wait(10)
            except subprocess.TimeoutExpired:
                self.app.kill()


def parse() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--app", type=Path, required=True, help="built app binary")
    parser.add_argument("--axdrive", type=Path, required=True, help="eval/app/axdrive.swift, compiled")
    parser.add_argument("--manifest", type=Path, required=True, help="eval/stt/download.py output")
    parser.add_argument("--max-cer-ja", type=float, required=True)
    parser.add_argument("--work", type=Path, required=True, help="new directory for screenshots and logs")
    parser.add_argument("--transcribe-timeout", type=int, default=900)
    parser.add_argument("--summary-timeout", type=int, default=1200)
    return parser.parse_args()


if __name__ == "__main__":
    run = Run(parse())
    try:
        run.main()
    finally:
        run.close()
