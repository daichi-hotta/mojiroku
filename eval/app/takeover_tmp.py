"""TEMPORARY (never merge): one long meeting with many pauses, to see what the app saves."""
import argparse
import json
import os
import signal
import subprocess
import sys
import time
import wave
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run as e2e  # noqa: E402

RATE = 48000


def sh(*cmd):
    return subprocess.run(cmd, capture_output=True, text=True).stdout


def pids(pattern):
    return sh("pgrep", "-f", pattern).split()


def read(path):
    with wave.open(str(path)) as w:
        data = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").reshape(-1, w.getnchannels())[:, 0]
        return data.astype(np.float32) / 32768, w.getframerate()


def rss(names):
    lines = [l.split(None, 2) for l in sh("ps", "-Ao", "rss,nlwp,comm" if False else "rss,pcpu,comm").splitlines()[1:]]
    return "; ".join(f"{n}: {sum(int(l[0]) for l in lines if n in l[2]) // 1024} MB, {sum(float(l[1]) for l in lines if n in l[2]):.0f}% cpu" for n in names)


p = argparse.ArgumentParser()
for name in ("app", "axdrive", "manifest", "work"):
    p.add_argument("--" + name, type=Path, required=True)
a = p.parse_args()
args = argparse.Namespace(app=a.app, axdrive=a.axdrive, manifest=a.manifest, work=a.work, max_cer_ja=9.0, row_timeout=120,
                          part="meeting", meeting_output="BlackHole 16ch", mic_output="BlackHole 2ch", crosstalk=False,
                          meeting_transcribe_timeout=600)
run = e2e.Run(args)
a.work.mkdir(parents=True)
records = [r for r in json.loads(a.manifest.read_text(encoding="utf-8"))["records"] if r["language"] == "ja"][:3]
clip = a.work / "ja.wav"
e2e.join_clips(records, a.manifest.parent, clip)
speech, rate = read(clip)
gap = np.zeros(int(2.5 * rate), dtype=np.float32)
unit = np.concatenate([speech, gap])
unit_s = len(unit) / rate
# Eight rounds of speech, 70 s of digital silence, then four more. One player for all of it.
SILENCE = 70
source = np.concatenate([unit] * 8 + [np.zeros(SILENCE * rate, dtype=np.float32)] + [unit] * 4)
long = a.work / "long.wav"
with wave.open(str(long), "wb") as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate)
    w.writeframes((source * 32767).astype("<i2").tobytes())
quiet_from = 8 * unit_s
events = [(10 + unit_s * 0, "player", .1), (10 + unit_s * 1, "coreaudiod", .1), (10 + unit_s * 2, "all", .1),
          (10 + unit_s * 3, "player", .3), (10 + unit_s * 4, "coreaudiod", .3), (10 + unit_s * 5, "driver", .1),
          (10 + unit_s * 6, "replayd", .3), (10 + unit_s * 7, "all", .3), (quiet_from + 12, "player", .1),
          (quiet_from + SILENCE + 10 + unit_s, "player", .1), (quiet_from + SILENCE + 10 + unit_s * 2, "all", .1)]
e2e.DATA_DIR.mkdir(parents=True, exist_ok=True)
(e2e.DATA_DIR / "settings.json").write_text(json.dumps({"language": "ja", "transcribe_language": "ja"}))
log_path = a.work / "app.log"
run.app = subprocess.Popen([str(a.app)], stdout=log_path.open("wb"), stderr=subprocess.STDOUT,
                           env={**os.environ, "MOJIROKU_NO_UPDATE_CHECK": "1"})
run.output_device("BlackHole 16ch")
run.start_meeting(first=True)
earlier = run.recording_ids()
time.sleep(1)
print("DIAG before:", rss(["mojiroku", "replayd", "coreaudiod"]), flush=True)
player = subprocess.Popen(["afplay", str(long)])
t0 = time.monotonic()
done = []
for at, who, secs in events:
    time.sleep(max(0, at - (time.monotonic() - t0)))
    parts = {"player": [str(player.pid)], "replayd": pids("replayd"), "coreaudiod": pids("/usr/sbin/coreaudiod"),
             "driver": pids("BlackHole") + pids("Driver-Service")}
    who_pids = sorted(set(sum(parts.values(), [str(run.app.pid)]))) if who == "all" else parts[who]
    subprocess.run(["sudo", "sh", "-c", f"kill -STOP {' '.join(who_pids)}; sleep {secs}; kill -CONT {' '.join(who_pids)}"])
    done.append((time.monotonic() - t0, who, secs))
    print(f"DIAG pause {who} {secs} s at {done[-1][0]:.1f}", log_path.read_text(errors='replace').count("set up again in"), "times set up again", flush=True)
player.wait(300)
print(f"DIAG player ended after {time.monotonic() - t0:.1f} s of {len(source) / rate:.1f}")
print("DIAG after:", rss(["mojiroku", "replayd", "coreaudiod"]), flush=True)
time.sleep(1)
run.ax("press", e2e.STOP_AND_SAVE, 10)
rid = run.wait_for_row(earlier)
time.sleep(3)
folder = e2e.DATA_DIR / "recordings"
print("DIAG files", [(f.name[-12:], round(read(f)[0].size / read(f)[1], 2)) for f in folder.glob(f"{rid}*.wav")])
track, track_rate = read(folder / f"{rid}-system.wav")
print("DIAG log", *[l for l in log_path.read_text(errors="replace").splitlines() if "system audio" in l], sep="\nDIAG   ")

# Compare envelopes in 10 ms steps, round by round.
def envelope(x, r):
    n = r // 100
    return np.sqrt((x[: len(x) // n * n].reshape(-1, n) ** 2).mean(axis=1))
es, et = envelope(source, rate), envelope(track, track_rate)
starts = [i * unit_s for i in range(8)] + [quiet_from + SILENCE + i * unit_s for i in range(4)]
for n, at in enumerate(starts):
    s = es[int(at * 100): int((at + unit_s) * 100)]
    best, lag = -1.0, 0
    for shift in range(0, 900):
        t = et[int(at * 100) + shift:][: len(s)]
        if len(t) < len(s):
            break
        c = float((s * t).sum() / (np.linalg.norm(s) * np.linalg.norm(t) + 1e-9))
        if c > best:
            best, lag = c, shift
    t = et[int(at * 100) + lag:][: len(s)]
    loud = s > 0.01
    lost = loud & (t < 1e-5)
    where = np.flatnonzero(lost) / 100
    print(f"DIAG round {n} from {at:.0f} s: lag {lag / 100:.2f} s, match {best:.3f}, lost {lost.sum() / 100:.2f} of {loud.sum() / 100:.1f} s"
          + (f", from {where[0]:.2f} to {where[-1]:.2f}" if len(where) else ""), flush=True)
half = track_rate // 2
print("DIAG zeros", "".join("X" if z > .99 else str(int(z * 10)) for z in
                            (track[: len(track) // half * half].reshape(-1, half) == 0).mean(axis=1)))
run.output_device("BlackHole 2ch")
run.close()
