"""TEMPORARY (never merge): run every remedy a few times."""
import array
import random
import subprocess
import sys
import time
import wave

noise = sys.argv[2]
values = array.array("h", (random.choice((-1, 1)) * random.randint(1, 6000) for _ in range(48000 * 30)))
with wave.open(noise, "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(48000)
    w.writeframes(values.tobytes())
REMEDIES = ["second", "second soon", "second, mic", "second soon, mic", "second soon, first stopped, mic"]
started = time.monotonic()
for n in range(3):
    for remedy in REMEDIES:
        if time.monotonic() - started > 14 * 60:
            break
        try:
            print(subprocess.run([sys.argv[1], remedy, noise], capture_output=True, text=True, timeout=40).stdout.strip(), flush=True)
        except subprocess.TimeoutExpired:
            print(f"DIAG {remedy} | hung", flush=True)
        subprocess.run(["killall", "afplay"], capture_output=True)
        time.sleep(0.5)
