"""TEMPORARY (never merge): repeat the meeting recording and compare what the app saved with a second
ScreenCaptureKit stream and with the loopback side of the output device."""
import argparse
from pathlib import Path
import json
import os
import subprocess
import sys
import time
import wave

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run as e2e  # noqa: E402

WINDOW = 0.5


def levels(samples: np.ndarray, rate: int) -> np.ndarray:
    n = int(rate * WINDOW)
    count = len(samples) // n
    blocks = samples[: count * n].reshape(count, n).astype(np.float64)
    rms = np.sqrt((blocks ** 2).mean(axis=1))
    return np.where(rms > 0, 20 * np.log10(np.maximum(rms, 1e-9)), -999.0)


def show(db: np.ndarray) -> str:
    """One character per half second: _ only zeros, . under -70 dB, then 0 (-70) to 9 (-7 and up)."""
    return "".join("_" if v <= -999 else "." if v < -70 else str(min(9, int((v + 70) // 7))) for v in db)


def read_wav(path: Path) -> tuple[np.ndarray, int]:
    with wave.open(str(path)) as w:
        data = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").reshape(-1, w.getnchannels())
        return data[:, 0].astype(np.float32) / 32768, w.getframerate()


def lost(source: np.ndarray, track: np.ndarray) -> tuple[int, list[int]]:
    """Best lag in windows, and the windows of the source that are loud there and silent in the track."""
    best, lag = -1.0, 0
    loud = source > -45
    for shift in range(0, 60):
        part = track[shift: shift + len(source)]
        hit = float((loud[: len(part)] & (part > -60)).sum() - (~loud[: len(part)] & (part > -60)).sum())
        if hit > best:
            best, lag = hit, shift
    part = track[lag: lag + len(source)]
    part = np.concatenate([part, np.full(len(source) - len(part), -999.0)])
    return lag, [i for i in range(len(source)) if loud[i] and part[i] < -60]


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--axdrive", type=Path, required=True)
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--minutes", type=float, default=40)
    parser.add_argument("--max-bad", type=int, default=2)
    a = parser.parse_args()
    args = argparse.Namespace(app=a.app, axdrive=a.axdrive, manifest=a.manifest, work=a.work, max_cer_ja=9.0,
                              row_timeout=120, part="meeting", meeting_output="BlackHole 16ch",
                              mic_output="BlackHole 2ch", crosstalk=False, meeting_transcribe_timeout=600)
    run = e2e.Run(args)
    a.work.mkdir(parents=True)
    manifest = json.loads(a.manifest.read_text(encoding="utf-8"))
    records = [r for r in manifest["records"] if r["language"] == "ja"][: e2e.CLIPS]
    audio = a.work / "ja.wav"
    seconds = e2e.join_clips(records, a.manifest.parent, audio)
    reference = "".join(r["reference"] for r in records)
    source = levels(*read_wav(audio))
    print("DIAG source  ", show(source), flush=True)
    e2e.DATA_DIR.mkdir(parents=True, exist_ok=True)
    (e2e.DATA_DIR / "settings.json").write_text(json.dumps({"language": "ja", "transcribe_language": "ja"}))
    log_path = a.work / "app.log"
    run.app = subprocess.Popen([str(a.app)], stdout=log_path.open("wb"), stderr=subprocess.STDOUT,
                               env={**os.environ, "MOJIROKU_NO_UPDATE_CHECK": "1"})
    run.output_device(args.meeting_output)
    started, bad, i = time.monotonic(), 0, 0
    try:
        while time.monotonic() - started < a.minutes * 60 and bad < a.max_bad:
            i += 1
            stop = a.work / f"stop{i}"
            sck, dev, probe_log = (a.work / f"{n}{i}" for n in ("sck.raw", "dev.raw", "probe.log"))
            probe = subprocess.Popen([str(a.probe), args.meeting_output, str(sck), str(dev), str(stop)],
                                     stdout=probe_log.open("wb"), stderr=subprocess.STDOUT)
            deadline = time.monotonic() + 20
            while "ready" not in probe_log.read_text(errors="replace") and time.monotonic() < deadline:
                time.sleep(0.2)
            log_from = log_path.stat().st_size
            run.start_meeting(first=i == 1)
            earlier = run.recording_ids()
            time.sleep(1)
            clock = time.strftime("%Y-%m-%d %H:%M:%S")
            run.play(audio, seconds)
            time.sleep(3)
            if not run.ax("press", e2e.STOP_AND_SAVE, 10):
                run.fail("could not stop")
            recording_id = run.wait_for_row(earlier)
            stop.touch()
            try:
                probe.wait(30)
            except subprocess.TimeoutExpired:
                probe.kill()
            _, segments = run.wait_for_transcript(earlier, 600)
            cer = e2e.score(reference, "".join(s[3].strip() for s in segments), "ja")["rate"]
            vad = [l for l in log_path.read_bytes()[log_from:].decode("utf-8", "replace").splitlines() if "stt vad" in l]
            tracks = {"app": read_wav(e2e.DATA_DIR / "recordings" / f"{recording_id}-system.wav")}
            for name, path in (("sck", sck), ("device", dev)):
                tracks[name] = (np.fromfile(path, dtype="<f4"), 48000)
            flagged = cer > 0.1
            print(f"DIAG #{i} at {clock}: CER {cer:.3f}; {vad[:1]}", flush=True)
            for name, (samples, rate) in tracks.items():
                db = levels(samples, rate)
                lag, missing = lost(source, db)
                zeros = float((samples == 0).mean()) if len(samples) else 1.0
                flagged = flagged or (name != "device" and len(missing) > 2)
                print(f"DIAG #{i} {name:7}{show(db)} | {len(samples) / rate:.1f} s, zeros {zeros:.0%},"
                      f" starts {lag * WINDOW:.1f}, lost {len(missing)} of {int((source > -45).sum())}: {missing[:60]}", flush=True)
            print(f"DIAG #{i} probe:", " / ".join(probe_log.read_text(errors="replace").splitlines())[:1500], flush=True)
            if flagged:
                bad += 1
                print(f"DIAG #{i} BAD", flush=True)
                logs = subprocess.run(["log", "show", "--start", clock, "--style", "compact", "--predicate",
                                       '(process == "replayd" OR process == "coreaudiod" OR process == "afplay" OR'
                                       ' (process == "mojiroku" AND (subsystem CONTAINS "coreaudio" OR subsystem CONTAINS "ReplayKit"'
                                       ' OR subsystem CONTAINS "ScreenCaptureKit"))) AND messageType != debug'],
                                      capture_output=True, text=True, timeout=300).stdout.splitlines()
                print(f"DIAG syslog {len(logs)} lines")
                for line in logs[:400]:
                    print("DIAG syslog", line[:260])
                ps = subprocess.run(["ps", "-Aro", "pcpu,comm"], capture_output=True, text=True).stdout.splitlines()[:8]
                print("DIAG ps", " / ".join(ps), flush=True)
            for path in (sck, dev):
                path.unlink(missing_ok=True)
    finally:
        print(f"DIAG done: {i} recordings, {bad} bad", flush=True)
        run.output_device(args.mic_output)
        run.close()


if __name__ == "__main__":
    main()
