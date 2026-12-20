"""python3 -m unittest discover -s eval/app"""

import array
import math
from pathlib import Path
import sys
import tempfile
import unittest
import wave

sys.path.insert(0, str(Path(__file__).resolve().parent))
import crosstalk  # noqa: E402


def tone(path: Path, seconds: float, amplitude: int) -> None:
    with wave.open(str(path), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(crosstalk.RATE)
        n = int(seconds * crosstalk.RATE)
        out.writeframes(array.array("h", (int(amplitude * math.sin(i / 7)) for i in range(n))).tobytes())


def dbfs(values) -> float:
    rms = math.sqrt(sum(v * v for v in values) / len(values)) / 32768
    return 20 * math.log10(max(rms, 1e-12))


def read(path: Path) -> array.array:
    with wave.open(str(path)) as source:
        values = array.array("h")
        values.frombytes(source.readframes(source.getnframes()))
    return values


class BuildTracks(unittest.TestCase):
    def test_levels_and_turns(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            own = [tmp / f"own{n}.wav" for n in range(3)]
            other = [tmp / f"other{n}.wav" for n in range(2)]
            for n, path in enumerate(own + other):
                tone(path, 1.0, 2000 + 3000 * n)  # different loudness per clip
            info = crosstalk.build_tracks(own, other, tmp / "mic.wav", tmp / "system.wav")
            mic, system = read(tmp / "mic.wav"), read(tmp / "system.wav")
            self.assertEqual(len(mic), len(system))
            start = info["other_start_ms"] * crosstalk.RATE // 1000
            # The user's first clip: loud on the mic, nothing on the system track.
            first = slice(0, crosstalk.RATE)
            self.assertAlmostEqual(dbfs(mic[first]), crosstalk.CLIP_DBFS, delta=0.5)
            self.assertTrue(all(v == 0 for v in system[:start]))
            # The other side's first clip: full level on the system track, the bleed on the mic.
            turn = slice(start, start + crosstalk.RATE)
            self.assertAlmostEqual(dbfs(system[turn]), crosstalk.CLIP_DBFS, delta=0.5)
            self.assertAlmostEqual(dbfs(mic[turn]), crosstalk.CLIP_DBFS - crosstalk.BLEED_DB, delta=0.5)


if __name__ == "__main__":
    unittest.main()
