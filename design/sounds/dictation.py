"""Makes the two sounds of dictation: python3 design/sounds/dictation.py (needs numpy).

A pen touches the paper and starts a line, and at the end it finishes the line and is put down.
Everything is computed here, so the sounds are free of other people's rights.
"""

import wave
from pathlib import Path

import numpy as np

RATE = 44_100
PEAK = 0.26
OUT = Path(__file__).parents[2] / "src-tauri" / "sounds"


def noise(seconds, low, high, shape, seed):
    """Noise between two frequencies, with a loudness over its length from 0 to 1."""
    count = int(seconds * RATE)
    spectrum = np.fft.rfft(np.random.default_rng(seed).normal(size=count))
    frequency = np.maximum(np.fft.rfftfreq(count, 1 / RATE), 1)
    middle, width = np.sqrt(low * high), np.log(np.sqrt(high / low))
    spectrum *= np.exp(-0.5 * (np.log(frequency / middle) / width) ** 2)
    sound = np.fft.irfft(spectrum, count)
    return sound / np.abs(sound).max() * shape(np.arange(count) / count)


def tap(seed):
    count = int(0.06 * RATE)
    time = np.arange(count) / RATE
    sound = 0.55 * np.sin(2 * np.pi * 310 * time) * np.minimum(1, time / 0.001) * np.exp(-time / 0.012)
    click = noise(0.02, 1800, 5200, lambda k: np.exp(-k * 7), seed)
    sound[: len(click)] += 0.8 * click
    return sound


def stroke(rises, seed):
    def shape(k):
        return np.sin(np.pi * k) ** 1.5 * (k if rises else 1 - k) * 1.6

    return 0.42 * noise(0.13, 2400, 7000, shape, seed)


def save(name, parts):
    sound = np.zeros(int(0.2 * RATE))
    for start, part in parts:
        start = int(start * RATE)
        part = part[: len(sound) - start]
        sound[start : start + len(part)] += part
    sound[-int(0.02 * RATE) :] *= np.linspace(1, 0, int(0.02 * RATE))
    sound *= PEAK / np.abs(sound).max()
    with wave.open(str(OUT / name), "wb") as file:
        file.setnchannels(1)
        file.setsampwidth(2)
        file.setframerate(RATE)
        file.writeframes((sound * 32767).astype("<i2").tobytes())


save("dictation-start.wav", [(0, tap(1)), (0.045, stroke(True, 2))])
save("dictation-end.wav", [(0, stroke(False, 3)), (0.12, 0.9 * tap(4))])
