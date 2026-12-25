"""TEMPORARY (never merge): many repairs in one meeting: does each one work, and does memory grow?"""
import argparse, json, os, random, array, signal, subprocess, sys, time, wave
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run as e2e  # noqa: E402


def sh(*cmd):
    return subprocess.run(cmd, capture_output=True, text=True).stdout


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
speech = a.work / "ja.wav"
e2e.join_clips(records, a.manifest.parent, speech)
noise = a.work / "noise.wav"
with wave.open(str(noise), "wb") as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(48000)
    w.writeframes(array.array("h", (random.choice((-1, 1)) * random.randint(1, 6000) for _ in range(48000 * 360))).tobytes())
e2e.DATA_DIR.mkdir(parents=True, exist_ok=True)
(e2e.DATA_DIR / "settings.json").write_text(json.dumps({"language": "ja", "transcribe_language": "ja"}))
log_path = a.work / "app.log"
run.app = subprocess.Popen([str(a.app)], stdout=log_path.open("wb"), stderr=subprocess.STDOUT,
                           env={**os.environ, "MOJIROKU_NO_UPDATE_CHECK": "1"})
run.output_device("BlackHole 16ch")
run.start_meeting(first=True)
earlier = run.recording_ids()
t0 = time.monotonic()


def sample(note):
    rss = {}
    for line in sh("ps", "-Ao", "pid,rss,comm").splitlines()[1:]:
        pid, kb, comm = line.split(None, 2)
        for name in ("MacOS/mojiroku", "replayd", "coreaudiod"):
            if comm.endswith(name):
                rss[name[-9:]] = int(kb) // 1024
    threads = len(sh("ps", "-M", str(run.app.pid)).splitlines()) - 1
    print(f"DIAG {note} {time.monotonic() - t0:5.0f} s: {rss} MB, {threads} threads, "
          f"{log_path.read_text(errors='replace').count('set up again in')} times set up again", flush=True)


sample("start")
player = subprocess.Popen(["afplay", str(noise)])
time.sleep(5)
for n in range(27):
    player.send_signal(signal.SIGSTOP); time.sleep(0.1); player.send_signal(signal.SIGCONT)
    time.sleep(12.5)
    sample("noise, paused")
player.wait(60)
time.sleep(5)
sample("quiet")
for _ in range(3):
    player = subprocess.Popen(["afplay", str(speech)])
    while player.poll() is None:
        time.sleep(4)
        sample("speech, not paused")
time.sleep(3)
run.ax("press", e2e.STOP_AND_SAVE, 10)
rid = run.wait_for_row(earlier)
time.sleep(3)
with wave.open(str(e2e.DATA_DIR / "recordings" / f"{rid}-system.wav")) as w:
    track, rate = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2"), w.getframerate()
n = rate // 100
zero = (track[: len(track) // n * n].reshape(-1, n) == 0).mean(axis=1) > 0.9
edges = np.flatnonzero(np.diff(np.concatenate([[0], zero.astype(int), [0]])))
print("DIAG holes (start, seconds):", [(round(s / 100, 1), round((e - s) / 100, 2)) for s, e in zip(edges[::2], edges[1::2])], flush=True)
print("DIAG log", *[l for l in log_path.read_text(errors="replace").splitlines() if "system audio" in l], sep="\nDIAG   ")
run.output_device("BlackHole 2ch")
run.close()
