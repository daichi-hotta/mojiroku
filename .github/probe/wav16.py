"""Write test WAVs: tone.wav (mono), and 16-channel files with the tone on chosen channels."""
import math, struct, sys
from pathlib import Path

RATE, SECONDS = 48000, 3
out = Path(sys.argv[1])
tone = [int(16000 * math.sin(2 * math.pi * 440 * n / RATE)) for n in range(RATE * SECONDS)]


def write(path, channels, on, extensible):
    data = b"".join(struct.pack("<" + "h" * channels, *[(t if c in on else 0) for c in range(channels)]) for t in tone)
    if extensible:
        fmt = struct.pack("<HHIIHHHHIH14s", 0xFFFE, channels, RATE, RATE * 2 * channels, 2 * channels, 16,
                          22, 16, 0, 1, b"\x00\x00\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71")
    else:
        fmt = struct.pack("<HHIIHH", 1, channels, RATE, RATE * 2 * channels, 2 * channels, 16)
    body = b"WAVE" + b"fmt " + struct.pack("<I", len(fmt)) + fmt + b"data" + struct.pack("<I", len(data)) + data
    path.write_bytes(b"RIFF" + struct.pack("<I", len(body)) + body)


write(out / "tone.wav", 1, {0}, False)
write(out / "hi.wav", 16, set(range(2, 16)), False)
write(out / "lo.wav", 16, {0, 1}, False)
write(out / "hi-discrete.wav", 16, set(range(2, 16)), True)
write(out / "lo-discrete.wav", 16, {0, 1}, True)
