"""Two meeting tracks with speaker bleed, for the app E2E's crosstalk check (ADR-0050).

The runner cannot record the user's voice on the microphone track alone: ScreenCaptureKit
records what every process plays, on any device and any channel (probes of 2026-12-20,
eval/app/README.md). So the E2E saves a short meeting, stops its transcription, and puts
these two tracks in place of what was recorded before the app transcribes it:

    mic     the user's clips at full level, then the other side's clips far quieter: the
            bleed of speakers into the microphone
    system  silence while the user speaks, then the other side's clips at full level

Standard library only, like the rest of eval/.
"""

from __future__ import annotations

import array
import math
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "pipeline"))
from check import RATE, read_pcm, write_wav  # noqa: E402

# Every clip is scaled to this level, so the margins below do not depend on how loud a
# FLEURS speaker happened to be.
CLIP_DBFS = -24.0
# The bleed on the microphone, below the other side's level on the system track. The private
# meeting behind ADR-0050 measured about 25 dB; the filter drops a mic segment that is quieter
# than the system track and at least 10 dB below the user's own level.
BLEED_DB = 20.0
# Long enough that Whisper usually ends a segment between two clips.
GAP_SECONDS = 2.5
# Between the user's last clip and the other side's first, so no segment spans both.
TURN_SECONDS = 3.0


def samples(pcm: bytes) -> array.array:
    values = array.array("h")
    values.frombytes(pcm)
    if sys.byteorder != "little":
        values.byteswap()
    return values


def to_pcm(values: list[float]) -> bytes:
    out = array.array("h", (max(-32768, min(32767, round(v))) for v in values))
    if sys.byteorder != "little":
        out.byteswap()
    return out.tobytes()


def scaled(values: array.array, dbfs: float) -> list[float]:
    rms = math.sqrt(sum(v * v for v in values) / max(1, len(values))) / 32768
    gain = 10 ** (dbfs / 20) / max(rms, 1e-9)
    return [v * gain for v in values]


def build_tracks(own: list[Path], other: list[Path], mic_path: Path, system_path: Path) -> dict:
    """Write the two tracks; return where the other side's turn starts and how long they are."""
    gap = [0.0] * int(RATE * GAP_SECONDS)

    def joined(paths: list[Path], dbfs: float) -> list[float]:
        out: list[float] = []
        for n, path in enumerate(paths):
            if n:
                out += gap
            out += scaled(samples(read_pcm(path)), dbfs)
        return out

    own_turn = joined(own, CLIP_DBFS) + [0.0] * int(RATE * TURN_SECONDS)
    other_turn = joined(other, CLIP_DBFS)
    bleed = [v * 10 ** (-BLEED_DB / 20) for v in other_turn]
    tail = [0.0] * int(RATE * 1.0)
    write_wav(mic_path, to_pcm(own_turn + bleed + tail))
    write_wav(system_path, to_pcm([0.0] * len(own_turn) + other_turn + tail))
    return {
        "own_seconds": len(own_turn) / RATE,
        "other_start_ms": len(own_turn) * 1000 // RATE,
        "seconds": (len(own_turn) + len(other_turn) + len(tail)) / RATE,
    }
