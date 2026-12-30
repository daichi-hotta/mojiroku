"""python3 -m unittest discover -s eval/app"""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from run import before_silence  # noqa: E402

RATE = 1000


class BeforeSilence(unittest.TestCase):
    def test_a_cut_and_a_fade(self):
        cut = [500] * 1000 + [0] * 600
        fade = [500] * 1000 + [2] * 10 + [0] * 500
        self.assertEqual(before_silence([0] * 900 + cut + fade, RATE), [
            (1.9, 0.6, [500, 500, 500, 500]),
            (3.51, 0.5, [2, 2, 2, 500]),
        ])

    def test_short_pauses_and_sound_alone_are_left_out(self):
        self.assertEqual(before_silence([500] * 1000 + [0] * 300 + [500] * 100, RATE), [])
        self.assertEqual(before_silence([], RATE), [])


if __name__ == "__main__":
    unittest.main()
