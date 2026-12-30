"""Drive the built app like a person: record public speech from a virtual microphone, wait for the
transcript and a summary, then record the same speech as the other side of a meeting, and check
the results in the app's SQLite database (Issue #175).

The runner must already route audio through a loopback device (BlackHole) so that what `afplay`
plays comes back as the default microphone input. The meeting part needs a second output device
that does not loop back (`--meeting-output`). `--part` runs only one of the two, so CI can run
them on two machines at once. `--crosstalk` adds the meeting crosstalk check (ADR-0050), which
the signed build runs. See eval/app/README.md.
"""

import argparse
import array
import json
import os
from pathlib import Path
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import time
import wave

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "stt"))
from check import join_clips  # noqa: E402
from metrics import score  # noqa: E402

sys.path.insert(0, str(Path(__file__).resolve().parent))
from crosstalk import BLEED_DB, build_tracks  # noqa: E402

DATA_DIR = Path.home() / "Library/Application Support/com.daichihotta.mojiroku"
# The folder of the bundle ID up to v0.13.0, which the app moves at its first start (ADR-0079).
OLD_DATA_DIR = DATA_DIR.with_name("com.daichi0812.mojiroku")
# The microphone and meeting parts play the first 3 Japanese clips of the manifest. The
# crosstalk check plays 4 as the user's voice, so the filter's minimum of 3 own-voice segments
# (crosstalk.rs) holds even when Whisper joins two of them, and the next 2 as the other side.
CLIPS = 3
OWN_CLIPS, OTHER_CLIPS = 4, 2
CROSSTALK_CLIPS = OWN_CLIPS + OTHER_CLIPS
# In the full meeting the player stands still for a moment while the first clip speaks. macOS then
# often loses its sound for the rest of the recording, unless the app sets up the capture again (ADR-0078).
PLAYER_PAUSE_AT, PLAYER_PAUSE = 8.0, 0.1
# Japanese UI labels the driver presses or waits for (frontend/src/i18n/ja.ts).
RECORD_MIC = "対面・ひとりで"  # the Home card that starts a microphone recording
MINUTES_TAB = "議事録"  # the detail screen opens on the transcript tab until minutes exist
CREATE_MINUTES = "議事録を作成"
NEW_RECORDING = "新しい録音"  # the sidebar button that opens Home
START_MEETING = "オンライン会議"  # the Home card that starts a meeting recording
STOP_AND_SAVE = "停止して保存"
HISTORY = "履歴"  # the sidebar entry
MIC_RECORDING = "録音中"  # the sidebar entry that leads back to a running microphone recording
CANCEL_JOB = "やめる"  # stops a transcription on the detail screen
CONFIRM_CANCEL = "中断する"  # asked only when the job is already running
TRANSCRIBE = "文字起こしする"
# The diagnostic line of crosstalk::filter_mic_track (crates/mojiroku-core/src/crosstalk.rs).
CROSSTALK_LINE = re.compile(r"meeting crosstalk: own voice (unknown|-?[0-9.]+ dBFS), dropped (\d+) of (\d+) mic segments")
# The log line when the app set up the sound capture again (src-tauri/src/system_audio.rs).
SET_UP_AGAIN = "system audio: no or broken sound, set up again"
# The mic track's speaker in a meeting (SELF_SPEAKER_ID in crates/mojiroku-core/src/merge.rs).
SELF_SPEAKER = "self"
IN_ROOM = ("同席者", "In-room ")  # room::is_room_label
# Words of the minutes progress lines (`templateModal.progress*` and `detail.*.creating` in ja.ts), printed while waiting.
PROGRESS_WORDS = ("DL中", "生成中", "待っています", "作成しています")


def before_silence(samples, rate: int, at_least: float = 0.4) -> list[tuple[float, float, list[int]]]:
    """Each run of exact zeros after some sound: its start and length in seconds, and how loud the sound was in the
    last 0.1, 1, 5 and 20 ms before it. The app tells a cut from a fade by that (capture_loss.rs)."""
    found, start = [], None
    for i in range(len(samples) + 1):
        if i < len(samples) and samples[i] == 0:
            start = i if start is None else start
            continue
        if start and i - start >= at_least * rate:
            spans = [max(1, int(rate * ms / 1000)) for ms in (0.1, 1, 5, 20)]
            loudest = [max(abs(s) for s in samples[max(0, start - span): start]) for span in spans]
            found.append((start / rate, (i - start) / rate, loudest))
        start = None
    return found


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
        self.rows: list[tuple[str, str, str, str]] = []
        self.started = time.monotonic()
        self.previous_step = self.started

    def step(self, name: str, result: str) -> None:
        now = time.monotonic()
        elapsed = f"{now - self.started:.0f} s"
        duration = f"{now - self.previous_step:.0f} s"
        self.previous_step = now
        self.rows.append((name, result, duration, elapsed))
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
        table = ["| Step | Result | Step time | Elapsed |", "|---|---|---|---|"]
        table += ["| " + " | ".join(row) + " |" for row in self.rows]
        text = "\n".join(["### App E2E (real app, virtual audio devices)", "", *table, ""])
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

    def wait_for_transcript(self, earlier: set[str], timeout: int) -> tuple[str, list[tuple]]:
        """Wait for the recording this run made; `earlier` holds the ids that existed before it."""
        deadline = time.monotonic() + timeout
        # Stop writes the recording row before transcribing. A failed stop (for example a silent
        # meeting) writes none and shows its reason only in a toast that lasts about 2 s, which the
        # screenshot taken right after Stop catches; so a missing row long after Stop is a failure.
        # A meeting stop first waits for a live Whisper call already running, which is slow on the
        # runner, hence the generous limit.
        row_deadline = time.monotonic() + self.args.row_timeout
        seen_row = False
        while time.monotonic() < deadline:
            if self.app.poll() is not None:
                self.fail(f"the app exited with {self.app.returncode} while transcribing")
            try:
                with self.db() as db:
                    new = [r for r in db.execute("SELECT id FROM recordings ORDER BY created_at DESC")
                           if r[0] not in earlier]
                    row = new[0] if new else None
                    seen_row = seen_row or row is not None
                    if row:
                        job = db.execute("SELECT status, error FROM jobs WHERE recording_id = ? AND kind != 'title'"
                                         " ORDER BY created_at DESC LIMIT 1", row).fetchone()
                        if job and job[0] == "failed":
                            self.fail(f"the transcription job failed: {job[1]}")
                        if job and job[0] == "done":
                            segments = db.execute("SELECT idx, start_ms, end_ms, text, speaker_id FROM segments"
                                                  " WHERE recording_id = ? ORDER BY idx", row).fetchall()
                            return row[0], segments
            except sqlite3.OperationalError:
                pass  # the app has not created the database or its tables yet
            # Checked after the query, so a row written just before the limit still counts.
            if not seen_row and time.monotonic() > row_deadline:
                self.fail(f"no recording was saved within {self.args.row_timeout} s of Stop;"
                          " see the screenshot taken after Stop")
            time.sleep(3)
        self.fail(f"no finished transcript within {timeout} s")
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
            # summarize() writes only on completion. Failures remain visible as role="alert" in the
            # Minutes tab.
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

    def output_device(self, name: str) -> None:
        try:
            subprocess.run(["SwitchAudioSource", "-t", "output", "-s", name], check=True, timeout=30,
                           capture_output=True)
        except (OSError, subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
            self.fail(f"could not switch the audio output to {name}: {error}")

    def wait_for_row(self, earlier: set[str]) -> str:
        """The id of the recording saved after Stop; `earlier` holds the ids that existed before."""
        deadline = time.monotonic() + self.args.row_timeout
        while time.monotonic() < deadline:
            if self.app.poll() is not None:
                self.fail(f"the app exited with {self.app.returncode} after Stop")
            new = self.recording_ids() - earlier
            if new:
                return new.pop()
            time.sleep(3)
        self.fail(f"no recording was saved within {self.args.row_timeout} s of Stop;"
                  " see the screenshot taken after Stop")
        raise AssertionError

    def start_meeting(self, first: bool) -> float:
        """Start an online meeting from Home; return when Start was pressed."""
        if not self.ax("press", NEW_RECORDING, 120 if first else 30):
            self.fail(f"could not open \"{NEW_RECORDING}\"")
        if not self.ax("press", START_MEETING, 120 if first else 60):
            self.fail(f"\"{START_MEETING}\" never appeared (is screen recording allowed?)")
        pressed_start = time.monotonic()
        self.screenshot("meeting-after-start")  # a failed start shows its reason only in a short toast
        if not self.ax("wait", STOP_AND_SAVE, 60):
            self.fail("the meeting recording did not start; see the screenshot taken after Start")
        self.step("Start meeting recording", "ok")
        return pressed_start

    def play(self, audio: Path, seconds: float, pause: bool = False) -> None:
        """Play a file with afplay on the current default output, with `pause` see PLAYER_PAUSE."""
        player = subprocess.Popen(["afplay", str(audio)])
        try:
            if pause:
                time.sleep(PLAYER_PAUSE_AT)
                player.send_signal(signal.SIGSTOP)
                time.sleep(PLAYER_PAUSE)
                player.send_signal(signal.SIGCONT)
            if player.wait(seconds + 60) != 0:
                self.fail(f"playing the clips failed: afplay ended with {player.returncode}")
        except subprocess.TimeoutExpired as error:
            player.kill()
            self.fail(f"playing the clips failed: {error}")

    def system_track(self, recording_id: str) -> str:
        """Where the saved sound of the other side holds exact zeros: that is lost sound or a pause."""
        saved = DATA_DIR / "recordings" / f"{recording_id}-system.wav"
        if not saved.exists():
            # The app keeps it as FLAC with the same samples once it has nothing else to do (ADR-0090).
            decoded = self.work / "system-track.wav"
            subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16", str(saved.with_suffix(".flac")), str(decoded)],
                           check=True)
            saved = decoded
        with wave.open(str(saved)) as track:
            samples, rate = array.array("h", track.readframes(track.getnframes())), track.getframerate()
        half = rate // 2
        shares = [samples[i: i + half].count(0) / half for i in range(0, len(samples) - half + 1, half)]
        picture = "".join("X" if share > 0.99 else str(int(share * 10)) for share in shares)
        cuts = "; ".join(f"{at:.2f} s for {long:.2f} s after {', '.join(map(str, loudest))}"
                         for at, long, loudest in before_silence(samples, rate))
        return (f"{len(samples) / rate:.0f} s, tenths of zeros in each half second: {picture};"
                f" zeros from (loudest of 32768 in the last 0.1, 1, 5 and 20 ms): {cuts}")

    def meeting(self, records: list[dict], audio: Path, seconds: float, full: bool = True) -> None:
        """Play the clips as the other side of a meeting; the microphone stays silent.

        With `full` false (the mic part in CI) it stops after the live transcript check: that
        meeting only proves live transcription still works after an offline transcription and a
        summary, which share the heavy-job permit with it. The meeting part checks the rest.

        ScreenCaptureKit records what every process plays, whatever the output device, so audio
        sent into the microphone's loopback would also reach the system track. The microphone is
        therefore left silent, and no segment may be attributed to the user.
        """
        args = self.args
        # Run on its own, the meeting is the first thing the app does after it starts, so the
        # buttons get the same 120 s as the Home card of the microphone part.
        pressed_start = self.start_meeting(first=args.part == "meeting")

        earlier = self.recording_ids()
        time.sleep(1)
        self.play(audio, seconds, pause=full)  # main() already routes the output to --meeting-output
        time.sleep(3)  # let the live transcript catch up with the end of the audio
        self.screenshot("meeting-live")
        if not self.ax("press", STOP_AND_SAVE, 10):
            self.fail(f"could not press \"{STOP_AND_SAVE}\"")
        pressed_stop = time.monotonic()
        self.screenshot("meeting-after-stop")  # catches the toast of a failed stop
        self.step("Play the clips as the other side and stop", "ok")

        if not full:
            recording_id = self.wait_for_row(earlier)
            with self.db() as db:
                live = [row[0] for row in db.execute(
                    "SELECT text FROM live_captions WHERE recording_id = ? ORDER BY start_ms, caption_id", (recording_id,))]
            if not "".join(text.strip() for text in live):
                self.fail("no live transcript was saved with a meeting started after the minutes")
            self.step("Live transcript after the minutes", f"{len(live)} lines")
            return

        recording_id, segments = self.wait_for_transcript(earlier, args.meeting_transcribe_timeout)
        self.screenshot("meeting-transcript")
        hypothesis = "".join(seg[3].strip() for seg in segments)
        if not hypothesis:
            self.fail("the meeting transcript is empty")
        reference = "".join(r["reference"] for r in records)
        result = score(reference, hypothesis, "ja")
        speakers = {seg[4] for seg in segments}
        self.step("Meeting transcript", f"{len(segments)} segments, CER {result['rate']:.3f}"
                  f" (limit {args.max_cer_ja}), speakers {sorted(map(str, speakers))}")
        (self.work / "meeting-transcript.txt").write_text(hypothesis + "\n", encoding="utf-8")
        again = (self.work / "app.log").read_text(encoding="utf-8", errors="replace").count(SET_UP_AGAIN)
        self.step("Sound after the player's pause",
                  f"capture set up again {again} times; system track {self.system_track(recording_id)}")
        if result["rate"] > args.max_cer_ja:
            self.fail(f"meeting CER {result['rate']:.3f} is over {args.max_cer_ja}")
        if not speakers - {None}:
            self.fail("no meeting segment has a speaker")
        if SELF_SPEAKER in speakers:
            self.fail("the other side's speech was attributed to the user, but the microphone was silent")

        with self.db() as db:
            # Set only when both tracks were kept (stop_meeting_recording in
            # src-tauri/src/commands/recording.rs); without it a missing mic track would also
            # leave no segment attributed to the user.
            offset = db.execute("SELECT mic_offset_ms, duration_ms FROM recordings WHERE id = ?",
                                (recording_id,)).fetchone()
            live = [row[0] for row in db.execute(
                "SELECT text FROM live_captions WHERE recording_id = ? ORDER BY start_ms, caption_id", (recording_id,))]
        if offset is None or offset[0] is None:
            self.fail("the meeting was saved without its microphone track")
        self.step("Microphone track", f"kept (mic_offset_ms {offset[0]})")
        # Stop must end the recording at once. It used to wait for a running live Whisper call
        # first, which on this runner added minutes of audio after Stop (2026-12-18).
        between = pressed_stop - pressed_start
        saved = offset[1] / 1000
        self.step("Meeting length", f"{saved:.0f} s saved, {between:.0f} s between Start and Stop")
        if saved > between + 15:
            self.fail(f"the meeting kept recording after Stop: {saved:.0f} s saved,"
                      f" {between:.0f} s between Start and Stop")
        live_text = "".join(text.strip() for text in live)
        if not live_text:
            self.fail("no live transcript was saved with the meeting")
        # Not held to a limit yet: until 2026-12-24 the live transcript fell far behind the audio on this
        # virtual machine (one line of 46 s). The first run after the fix had a CER of 0.034.
        live_result = score(reference, live_text, "ja")
        self.step("Live transcript", f"{len(live)} lines, CER {live_result['rate']:.3f} (not checked)")
        (self.work / "meeting-live.txt").write_text(live_text + "\n", encoding="utf-8")

    def main(self) -> None:
        args = self.args
        self.work.mkdir(parents=True)
        manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
        ja = [r for r in manifest["records"] if r["language"] == "ja"]
        records = ja[:CLIPS]
        audio = self.work / "ja.wav"
        seconds = join_clips(records, args.manifest.parent, audio)
        self.step("Input", f"{len(records)} FLEURS ja clips, {seconds:.0f} s")
        if args.crosstalk and len(ja) < CROSSTALK_CLIPS:
            raise SystemExit(f"--crosstalk needs {CROSSTALK_CLIPS} ja clips in the manifest"
                             f" (eval/stt/download.py --limit {CROSSTALK_CLIPS}), found {len(ja)}")

        # Start like an update from v0.13.0: the settings and the models are in the old folder.
        if subprocess.run(["pgrep", "-x", args.app.name], stdout=subprocess.DEVNULL).returncode == 0:
            raise SystemExit("mojiroku is running and uses the folders that this test renames. Quit it first.")
        # Any other link is one that the user made, to data on another disk.
        if OLD_DATA_DIR.is_symlink() and OLD_DATA_DIR.resolve() == DATA_DIR.resolve():
            OLD_DATA_DIR.unlink()
        elif OLD_DATA_DIR.is_symlink() or OLD_DATA_DIR.exists():
            raise SystemExit(f"{OLD_DATA_DIR} has data of mojiroku 0.13.0 or earlier, or of a run that stopped"
                             " early. The app would move it, so put the folder somewhere else first.")
        DATA_DIR.mkdir(parents=True, exist_ok=True)
        # Japanese UI and a Japanese transcription hint, like a Japanese user's Settings.
        (DATA_DIR / "settings.json").write_text(
            json.dumps({"language": "ja", "transcribe_language": "ja"}), encoding="utf-8")
        DATA_DIR.rename(OLD_DATA_DIR)

        log = (self.work / "app.log").open("wb")
        # The app asks mojiroku.com for updates at every launch, and those are counted as usage
        # (ADR-0055). A test launch is not usage.
        self.app = subprocess.Popen([str(args.app)], stdout=log, stderr=subprocess.STDOUT,
                                    env={**os.environ, "MOJIROKU_NO_UPDATE_CHECK": "1"})
        self.check_data_move()
        if args.part in ("all", "mic"):
            self.microphone(records, audio, seconds)
        if args.meeting_output and args.part != "none":
            # The mic part records a short check meeting after the minutes; see meeting().
            # Keep Core Audio's route stable from before ScreenCaptureKit starts until Stop.
            self.output_device(args.meeting_output)
            try:
                self.meeting(records, audio, seconds, full=args.part != "mic")
            finally:
                self.output_device(args.mic_output)
        if args.crosstalk:
            # The same route for its short meeting; the prepared tracks need no playback.
            self.output_device(args.meeting_output)
            try:
                self.crosstalk(ja[:OWN_CLIPS], ja[OWN_CLIPS:CROSSTALK_CLIPS])
            finally:
                self.output_device(args.mic_output)
        self.report()

    def check_data_move(self) -> None:
        """The app takes over the data of the old bundle ID and leaves a link behind."""
        deadline = time.monotonic() + 120
        while not (DATA_DIR / "mojiroku.db").exists():
            if time.monotonic() > deadline or self.app.poll() is not None:
                self.fail("the app did not open its database in the new data folder")
            time.sleep(1)
        if not (DATA_DIR / "settings.json").exists() or not OLD_DATA_DIR.is_symlink():
            self.fail("the app did not move the data of the old bundle ID")
        self.step("Move the data of the old bundle ID", "ok")

    def microphone(self, records: list[dict], audio: Path, seconds: float) -> None:
        """Record the clips from the virtual microphone, then check the transcript and minutes."""
        args = self.args
        if not self.ax("press", RECORD_MIC, 120):
            self.fail(f"the home screen never showed an enabled \"{RECORD_MIC}\" button")
        if not self.ax("wait", STOP_AND_SAVE, 30):
            self.fail("recording did not start")
        self.step("Start microphone recording", "ok")
        self.screenshot("recording")
        # Leave the recording screen while it records, and come back through the sidebar.
        if not self.ax("press", HISTORY, 30):
            self.fail(f"could not open \"{HISTORY}\" while recording")
        deadline = time.monotonic() + 30
        while any(STOP_AND_SAVE in label for label in self.screen_text()):
            if time.monotonic() > deadline:
                self.fail(f"\"{HISTORY}\" did not leave the recording screen")
            time.sleep(1)
        self.screenshot("history-while-recording")
        if not self.ax("press", MIC_RECORDING, 30):
            self.fail(f"the sidebar showed no \"{MIC_RECORDING}\" entry while recording")
        if not self.ax("wait", STOP_AND_SAVE, 30):
            self.fail(f"\"{MIC_RECORDING}\" did not lead back to the recording")
        self.step("History while recording, then back", "ok")

        # A local run may reuse a data folder with recordings and minutes from an earlier run.
        earlier = self.recording_ids()
        time.sleep(1)
        try:
            subprocess.run(["afplay", str(audio)], check=True, timeout=seconds + 60)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
            self.fail(f"playing the clips failed: {error}")
        time.sleep(1.5)
        if not self.ax("press", STOP_AND_SAVE, 10):
            self.fail(f"could not press \"{STOP_AND_SAVE}\"")
        self.screenshot("after-stop")
        self.step("Play the clips and stop", "ok")

        recording_id, segments = self.wait_for_transcript(earlier, args.transcribe_timeout)
        hypothesis = "".join(seg[3].strip() for seg in segments)
        if not hypothesis:
            self.fail("the transcript is empty")
        result = score("".join(r["reference"] for r in records), hypothesis, "ja")
        self.step("Transcript", f"{len(segments)} segments, CER {result['rate']:.3f} (limit {args.max_cer_ja})")
        (self.work / "transcript.txt").write_text(hypothesis + "\n", encoding="utf-8")
        self.screenshot("transcript")
        if result["rate"] > args.max_cer_ja:
            self.fail(f"CER {result['rate']:.3f} is over {args.max_cer_ja}")

        if not self.ax("press", MINUTES_TAB, 60):
            self.fail(f"could not open the \"{MINUTES_TAB}\" tab on the recording")
        if not self.ax("press", CREATE_MINUTES, 60):
            self.fail(f"could not press \"{CREATE_MINUTES}\" on the recording")
        summary = self.wait_for_summary(recording_id).strip()
        (self.work / "summary.md").write_text(summary + "\n", encoding="utf-8")
        if not summary:
            self.fail("the summary is empty")
        self.step("Minutes", f"{len(summary)} characters")
        self.screenshot("minutes")

    def job(self, recording_id: str) -> tuple[str, str, str | None] | None:
        """The newest transcription job of a recording: (id, status, error)."""
        with self.db() as db:
            return db.execute("SELECT id, status, error FROM jobs WHERE recording_id = ? AND kind != 'title'"
                              " ORDER BY created_at DESC LIMIT 1", (recording_id,)).fetchone()

    def jobs_left(self) -> int:
        with self.db() as db:
            return db.execute("SELECT COUNT(*) FROM jobs WHERE status IN ('pending', 'running')").fetchone()[0]

    def crosstalk(self, own: list[dict], other: list[dict]) -> None:
        """Check that the app drops the speakers' bleed from the user's track (ADR-0050).

        The runner cannot play the user's voice into the microphone alone (eval/app/crosstalk.py),
        so a short meeting is saved, its transcription stopped, and its two tracks replaced
        with prepared ones before 「文字起こしする」. The app then runs its own meeting
        transcription on them, crosstalk filter included, as it does after any meeting.
        """
        args = self.args
        cache = args.manifest.parent
        mic_wav, system_wav = self.work / "crosstalk-mic.wav", self.work / "crosstalk-system.wav"
        tracks = build_tracks([cache / r["audio"] for r in own], [cache / r["audio"] for r in other],
                              mic_wav, system_wav)
        self.step("Crosstalk input", f"own voice {len(own)} clips then the other side {len(other)} clips,"
                  f" {tracks['seconds']:.0f} s, bleed {BLEED_DB:.0f} dB below on the mic")

        # Any sound on the system track saves the meeting; the first clip is enough.
        self.start_meeting(first=args.part == "none")
        earlier = self.recording_ids()
        time.sleep(1)
        self.play(cache / other[0]["audio"], 60)
        if not self.ax("press", STOP_AND_SAVE, 10):
            self.fail(f"could not press \"{STOP_AND_SAVE}\"")
        self.screenshot("crosstalk-after-stop")
        recording_id = self.wait_for_row(earlier)

        # Stop the transcription of what was recorded. A running job asks first.
        if not self.ax("press", CANCEL_JOB, 120):
            self.fail(f"no \"{CANCEL_JOB}\" on the saved meeting")
        self.ax("press", CONFIRM_CANCEL, 10)
        deadline = time.monotonic() + 600
        while (job := self.job(recording_id)) is None or job[1] in ("pending", "running"):
            if time.monotonic() > deadline:
                self.fail(f"the transcription did not stop within 600 s of \"{CANCEL_JOB}\"")
            time.sleep(3)
        if job[1] != "canceled":
            self.fail(f"the transcription ended as {job[1]} before it could be stopped")
        recordings = DATA_DIR / "recordings"
        # With no job left, also none for a title, the app makes the tracks smaller (ADR-0090). Not
        # under its hands.
        deadline = time.monotonic() + 600
        while self.jobs_left():
            if time.monotonic() > deadline:
                self.fail("another job did not end within 600 s")
            time.sleep(3)
        deadline = time.monotonic() + 60
        for name in ("mic", "system"):
            target = recordings / f"{recording_id}-{name}"
            while target.with_suffix(".wav").exists() or not target.with_suffix(".flac").exists():
                if time.monotonic() > deadline:
                    left = sorted(p.name for p in recordings.glob(f"{recording_id}*"))
                    self.fail(f"the {name} track is not kept as FLAC within 60 s: {left}")
                time.sleep(1)
        for name, path in (("mic", mic_wav), ("system", system_wav)):
            target = recordings / f"{recording_id}-{name}"
            target.with_suffix(".flac").unlink()
            shutil.copyfile(path, target.with_suffix(".wav"))
        with self.db() as db:
            offset = db.execute("SELECT mic_offset_ms FROM recordings WHERE id = ?", (recording_id,)).fetchone()[0]
        self.step("Replace the meeting's tracks", f"canceled job {job[0]}, mic_offset_ms {offset}")

        log = self.work / "app.log"
        log_start = log.stat().st_size
        if not self.ax("press", TRANSCRIBE, 60):
            self.fail(f"no \"{TRANSCRIBE}\" after the transcription was stopped")
        deadline = time.monotonic() + args.crosstalk_transcribe_timeout
        while (job := self.job(recording_id)) is None or job[1] != "done":
            if self.app.poll() is not None:
                self.fail(f"the app exited with {self.app.returncode} while transcribing")
            if job and job[1] == "failed":
                self.fail(f"the transcription job failed: {job[2]}")
            if time.monotonic() > deadline:
                self.fail(f"no finished transcript within {args.crosstalk_transcribe_timeout} s")
            time.sleep(3)
        self.screenshot("crosstalk-transcript")

        with log.open("rb") as handle:
            handle.seek(log_start)
            found = CROSSTALK_LINE.findall(handle.read().decode("utf-8", errors="replace"))
        if not found:
            self.fail("the app printed no \"meeting crosstalk\" line: the filter did not run")
        own_voice, dropped, total = found[-1]
        self.step("Crosstalk filter", f"own voice {own_voice}, dropped {dropped} of {total} mic segments")
        if own_voice == "unknown":
            self.fail("the filter did not find the user's voice, so it dropped nothing")
        if int(dropped) < 1:
            self.fail("the filter dropped none of the bleed segments")

        with self.db() as db:
            segments = db.execute("SELECT start_ms, end_ms, text, speaker_id FROM segments WHERE recording_id = ?"
                                  " ORDER BY idx", (recording_id,)).fetchall()
            labels = dict(db.execute("SELECT speaker_id, label FROM speakers WHERE recording_id = ?",
                                     (recording_id,)))
        # The user's clips can have several readers, and the app then finds several people in the room.
        at_the_mic = {SELF_SPEAKER} | {speaker for speaker, label in labels.items() if label.startswith(IN_ROOM)}
        mine = [seg for seg in segments if seg[3] in at_the_mic]
        theirs = [seg for seg in segments if seg[3] not in at_the_mic]
        (self.work / "crosstalk-transcript.txt").write_text(
            "".join(f"{seg[0]}-{seg[1]} {seg[3]}: {seg[2].strip()}\n" for seg in segments), encoding="utf-8")
        # merge_tracks shifts the later track by the offset; undo that to get the time in the mic
        # file. The user's turn ends TURN_SECONDS before the other side's, so a segment of the
        # user's that starts after it can only be bleed.
        late = [seg for seg in mine if seg[0] - max(offset or 0, 0) >= tracks["other_start_ms"] - 1000]
        if late:
            self.fail(f"{len(late)} segments during the other side's turn are attributed to the user:"
                      f" {late[0][2].strip()[:60]}")
        for name, rows, refs in (("user", mine, own), ("other side", theirs, other)):
            text = "".join(seg[2].strip() for seg in rows)
            if not text:
                self.fail(f"no transcript for the {name}")
            result = score("".join(r["reference"] for r in refs), text, "ja")
            self.step(f"Crosstalk transcript, {name}", f"{len(rows)} segments, CER {result['rate']:.3f}"
                      f" (limit {args.max_cer_ja})")
            if result["rate"] > args.max_cer_ja:
                self.fail(f"the {name}'s CER {result['rate']:.3f} is over {args.max_cer_ja}")
        if not {seg[3] for seg in theirs} - {None}:
            self.fail("no segment of the other side has a speaker")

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
    # A meeting took 12 to 13.5 min from Stop to the transcript on the runner (2026-12-18).
    parser.add_argument("--meeting-transcribe-timeout", type=int, default=1500)
    parser.add_argument("--row-timeout", type=int, default=300,
                        help="seconds after Stop within which the recording must be saved")
    parser.add_argument("--mic-output", default="BlackHole 2ch",
                        help="output device that loops back into the default microphone")
    parser.add_argument("--meeting-output",
                        help="output device that does not reach the microphone; runs the meeting part")
    parser.add_argument("--part", choices=("all", "mic", "meeting", "none"), default="all",
                        help="mic: microphone recording and minutes, then (with --meeting-output) a meeting"
                             " checked only for its live transcript; meeting: the full meeting only (needs"
                             " --meeting-output); all: both in full, the meeting only with --meeting-output;"
                             " none: neither (with --crosstalk)")
    parser.add_argument("--crosstalk", action="store_true",
                        help="then check the meeting crosstalk filter on prepared tracks (needs"
                             " --meeting-output and 6 ja clips in the manifest)")
    parser.add_argument("--crosstalk-transcribe-timeout", type=int, default=2400)
    args = parser.parse_args()
    if args.part == "meeting" and not args.meeting_output:
        parser.error("--part meeting needs --meeting-output")
    if args.crosstalk and not args.meeting_output:
        parser.error("--crosstalk needs --meeting-output")
    if args.part == "none" and not args.crosstalk:
        parser.error("--part none runs nothing without --crosstalk")
    return args


if __name__ == "__main__":
    run = Run(parse())
    try:
        run.main()
    finally:
        run.close()
