"""TEMPORARY (never merge): pause the audio processes for a moment while sound plays, then see who stays broken.

Stream A runs the whole time, stream B starts after the pause, and the player is restarted near the end.
"""
import subprocess
import sys
import time
import wave
from collections import Counter
from pathlib import Path

import numpy as np

PROBE, WORK, MINUTES = sys.argv[1], Path(sys.argv[2]), float(sys.argv[3])
WORK.mkdir(parents=True, exist_ok=True)
noise = WORK / "noise.wav"
rng = np.random.default_rng(1)
with wave.open(str(noise), "wb") as w:
    w.setnchannels(2)
    w.setsampwidth(2)
    w.setframerate(48000)
    mono = (rng.uniform(-0.2, 0.2, 48000 * 60) * 32767).astype("<i2")
    mono[mono == 0] = 1
    w.writeframes(np.repeat(mono, 2).tobytes())


def sh(*cmd: str) -> str:
    return subprocess.run(cmd, capture_output=True, text=True).stdout


def pids(pattern: str) -> list[str]:
    return sh("pgrep", "-f", pattern).split()


def zeros(path: Path) -> np.ndarray:
    return np.fromfile(path, dtype="<f4") == 0


def show(z: np.ndarray) -> str:
    """Share of exact zeros per half second in tenths, X = all."""
    n = 24000
    return "".join("X" if s > 0.995 else str(int(s * 10)) for s in z[: len(z) // n * n].reshape(-1, n).mean(axis=1))


def runs(z: np.ndarray) -> str:
    if not len(z):
        return "-"
    edges = np.flatnonzero(np.diff(z.astype(np.int8))) + 1
    parts = np.split(z, edges)[1:-1]
    top = [Counter(len(p) for p in parts if bool(p[0]) == kind).most_common(3) for kind in (True, False)]
    return f"zero runs {top[0]}, sound runs {top[1]}"


class Stream:
    def __init__(self, name: str, device: str):
        self.raw, self.dev, self.log, self.stop_file = (WORK / f"{name}.{x}" for x in ("raw", "dev", "log", "stop"))
        for p in (self.raw, self.dev, self.log, self.stop_file):
            p.unlink(missing_ok=True)
        self.proc = subprocess.Popen([PROBE, device, str(self.raw), str(self.dev), str(self.stop_file)],
                                     stdout=self.log.open("wb"), stderr=subprocess.STDOUT)
        end = time.monotonic() + 15
        while "ready" not in self.log.read_text(errors="replace") and time.monotonic() < end:
            time.sleep(0.05)

    def finish(self) -> np.ndarray:
        self.stop_file.touch()
        try:
            self.proc.wait(20)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        return zeros(self.raw)


def play() -> subprocess.Popen:
    return subprocess.Popen(["afplay", str(noise)])


def targets(who: str, player: subprocess.Popen, a: Stream) -> list[str]:
    parts = {
        "player": [str(player.pid)],
        "replayd": pids("replayd"),
        "coreaudiod": pids("/usr/sbin/coreaudiod"),
        "driver": pids("BlackHole") + pids("Driver-Service"),
    }
    if who == "all":
        return sorted(set(sum(parts.values(), [str(a.proc.pid)])))
    return parts[who]


print("DIAG devices:", " / ".join(sh("SwitchAudioSource", "-a", "-t", "output").splitlines()))
print("DIAG audio processes:", " / ".join(l for l in sh("ps", "-Ao", "pid,comm").splitlines()
                                            if any(k in l.lower() for k in ("audio", "replayd", "blackhole"))))
devices = ["BlackHole 16ch"] + [d for d in sh("SwitchAudioSource", "-a", "-t", "output").splitlines()
                                 if "BlackHole" not in d][:1]
plan = [(who, ms) for ms in (100, 300) for who in ("none", "all", "player", "coreaudiod", "replayd", "driver")]
started = time.monotonic()
round_no = 0
while time.monotonic() - started < MINUTES * 60:
    round_no += 1
    for device in devices:
        for who, ms in plan:
            if time.monotonic() - started > MINUTES * 60:
                break
            if who == "none" and (ms == 300 or round_no > 1):
                continue
            sh("SwitchAudioSource", "-t", "output", "-s", device)
            time.sleep(0.5)
            a = Stream("a", device)
            t0 = time.monotonic()
            player = play()
            time.sleep(5)
            stopped = []
            if who != "none":
                stopped = targets(who, player, a)
                if stopped:
                    # One shell, so that the pause is as short as asked for.
                    subprocess.run(["sudo", "sh", "-c", f"kill -STOP {' '.join(stopped)}; sleep {ms / 1000};"
                                    f" kill -CONT {' '.join(stopped)}"], check=False)
            hit = time.monotonic() - t0
            time.sleep(5)
            b = Stream("b", device)
            b_at = time.monotonic() - t0
            time.sleep(4)
            player.kill()
            player.wait()
            player = play()
            again = time.monotonic() - t0
            time.sleep(5)
            zb, za = b.finish(), a.finish()
            player.kill()
            player.wait()
            tail = za[int((hit + 1.5) * 48000): int((again - 1) * 48000)]
            print(f"DIAG {device} | pause {who} {ms} ms, {len(stopped)} processes, at {hit:.1f} s; B from {b_at:.1f} s;"
                  f" new player at {again:.1f} s | between: {tail.mean() if len(tail) else 1:.0%} zeros, {runs(tail)}", flush=True)
            print("DIAG    A", show(za), flush=True)
            print("DIAG    B", " " * int(b_at * 2) + show(zb), flush=True)
print("DIAG done")
